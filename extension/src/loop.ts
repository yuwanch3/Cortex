import type { SiteAdapter } from './adapters/types';
import { commandKey, parseCommandBlocks } from './parser';
import {
  COMMAND_LIMIT_MESSAGE,
  formatParserError,
  formatResult,
  type CallResult,
  type CommandName,
  type CommandParams,
  type ParsedCommand,
} from './protocol';
import { errorMessage } from './settings';

export interface Transport {
  call(command: CommandName, params: CommandParams, scope: string[]): Promise<CallResult>;
}

export type LoopPhase = 'idle' | 'active' | 'executing' | 'stopped';

export interface LoopStatus {
  phase: LoopPhase;
  detail: string;
}

export interface LoopView {
  setStatus(status: LoopStatus): void;
  showError(message: string, copyText: string): void;
  clearError(): void;
}

export interface LoopOptions {
  adapter: SiteAdapter;
  transport: Transport;
  view: LoopView;
  instruction: string;
  /** Lama balasan AI harus tidak berubah sebelum dianggap utuh. */
  stableMs?: number;
  maxCommands?: number;
  now?: () => number;
}

export interface ActivationResult {
  ok: boolean;
  message: string;
}

interface SeenMessage {
  key: string;
  text: string;
  since: number;
}

/**
 * Orkestrasi loop Cortex di halaman chat, tanpa ketergantungan DOM.
 * `tick()` dipanggil berkala oleh content script; pengujian memanggilnya
 * langsung dengan adapter, transport, dan jam palsu.
 */
export class VaultLoop {
  private active = false;
  private scope: string[] = [];
  private session = 0;
  private busy = false;
  private executedKeys = new Set<string>();
  private commandCount = 0;
  private limitNotified = false;
  private extensionSentCount = 0;
  private lastRealUserCount = 0;
  private lastSeen: SeenMessage | null = null;
  /** Balasan yang sudah ada sebelum aktivasi; diabaikan sampai giliran baru muncul. */
  private ignoredAssistantKey: string | null = null;

  private readonly stableMs: number;
  private readonly maxCommands: number;
  private readonly now: () => number;

  constructor(private readonly options: LoopOptions) {
    this.stableMs = options.stableMs ?? 800;
    this.maxCommands = options.maxCommands ?? 5;
    this.now = options.now ?? (() => Date.now());
  }

  isActive(): boolean {
    return this.active;
  }

  getScope(): string[] {
    return [...this.scope];
  }

  /** Menyisipkan instruksi awal lalu mengirimnya ke AI. */
  async activate(scope: string[]): Promise<ActivationResult> {
    const session = ++this.session;
    this.active = true;
    this.busy = true;
    this.scope = [...scope];
    this.executedKeys.clear();
    this.commandCount = 0;
    this.limitNotified = false;
    this.extensionSentCount = 0;
    this.lastSeen = null;
    this.lastRealUserCount = this.safeUserMessageCount();
    this.ignoredAssistantKey = this.safeLastAssistantKey();

    this.options.view.clearError();
    this.options.view.setStatus({ phase: 'active', detail: 'Menyisipkan instruksi awal...' });

    const delivered = await this.deliver(this.options.instruction, session);
    if (this.session !== session) {
      return { ok: false, message: 'Aktivasi dibatalkan.' };
    }
    this.busy = false;

    if (!delivered) {
      this.active = false;
      this.options.view.setStatus({ phase: 'stopped', detail: 'Gagal mengaktifkan Vault.' });
      return { ok: false, message: 'Gagal menyisipkan instruksi awal ke kotak chat.' };
    }

    this.setActiveStatus();
    return { ok: true, message: 'Vault aktif.' };
  }

  /** Menghentikan loop; hasil operasi yang masih berjalan diabaikan. */
  deactivate(): void {
    this.active = false;
    this.session += 1;
    this.busy = false;
    this.scope = [];
    this.lastSeen = null;
    this.ignoredAssistantKey = null;
    this.options.view.setStatus({ phase: 'stopped', detail: 'Vault dihentikan.' });
  }

  /** Dipanggil berkala oleh content script. */
  tick(): void {
    if (!this.active || this.busy) return;

    this.updateUserTurn();
    const adapter = this.options.adapter;

    if (adapter.isGenerating()) {
      this.lastSeen = null;
      return;
    }

    const message = adapter.lastAssistantMessage();
    if (!message) {
      this.lastSeen = null;
      return;
    }
    if (this.ignoredAssistantKey !== null) {
      if (message.key === this.ignoredAssistantKey) {
        this.lastSeen = null;
        return;
      }
      this.ignoredAssistantKey = null;
    }

    const now = this.now();
    if (
      !this.lastSeen ||
      this.lastSeen.key !== message.key ||
      this.lastSeen.text !== message.text
    ) {
      this.lastSeen = { key: message.key, text: message.text, since: now };
      return;
    }
    if (now - this.lastSeen.since < this.stableMs) return;

    const parsed = parseCommandBlocks(message.blocks);
    if (parsed.kind === 'none') return;

    const keyBase = `${adapter.conversationKey()}:${message.key}:`;

    if (parsed.kind === 'error') {
      const key = `${keyBase}error:${parsed.message}`;
      if (this.executedKeys.has(key)) return;
      if (this.limitReached(key, 'parser')) return;
      this.executedKeys.add(key);
      this.commandCount += 1;
      this.startBackgroundTask((session) =>
        this.deliver(formatParserError(parsed.message), session),
      );
      return;
    }

    const command = parsed.command;
    const key = `${keyBase}${commandKey(command)}`;
    if (this.executedKeys.has(key)) return;
    if (this.limitReached(key, command.command)) return;

    this.executedKeys.add(key);
    this.commandCount += 1;
    const session = this.session;
    this.busy = true;
    this.options.view.setStatus({
      phase: 'executing',
      detail: `Menjalankan ${command.command}...`,
    });
    void this.execute(command, session);
  }

  /**
   * Menegakkan batas perintah per pesan pengguna. Saat batas tercapai, perintah
   * ditandai sudah diproses dan pesan batas dikirim sekali per pesan pengguna.
   */
  private limitReached(key: string, command: string): boolean {
    if (this.commandCount < this.maxCommands) return false;
    // Tetap tandai supaya perintah lama tidak dieksekusi setelah pengguna mengirim pesan baru.
    this.executedKeys.add(key);
    if (this.limitNotified) return true;
    this.limitNotified = true;
    this.startBackgroundTask((session) =>
      this.deliver(formatResult(command, false, COMMAND_LIMIT_MESSAGE), session),
    );
    return true;
  }

  private startBackgroundTask(task: (session: number) => Promise<boolean>): void {
    const session = this.session;
    this.busy = true;
    void (async () => {
      try {
        await task(session);
      } finally {
        if (this.session === session) {
          this.busy = false;
          this.setActiveStatus();
        }
      }
    })();
  }

  private async execute(command: ParsedCommand, session: number): Promise<void> {
    try {
      let result: CallResult;
      try {
        result = await this.options.transport.call(command.command, command.params, [
          ...this.scope,
        ]);
      } catch (error) {
        result = {
          ok: false,
          text: `Gagal menghubungi daemon Cortex: ${errorMessage(error)}`,
        };
      }
      if (this.session !== session) return;
      const text = formatResult(command.command, result.ok, result.text);
      await this.deliver(text, session);
    } finally {
      if (this.session === session) {
        this.busy = false;
        this.setActiveStatus();
      }
    }
  }

  /** Mengetik teks ke editor lalu mengirimnya. Gagal → panel error + salin. */
  private async deliver(text: string, session: number): Promise<boolean> {
    if (this.session !== session) return false;

    let inserted = false;
    try {
      inserted = await this.options.adapter.insertText(text);
    } catch {
      inserted = false;
    }
    if (this.session !== session) return false;
    if (!inserted) {
      this.options.view.showError(
        'Gagal mengetik teks ke kotak chat. Salin manual lalu kirim.',
        text,
      );
      return false;
    }

    let sent = false;
    try {
      sent = await this.options.adapter.send();
    } catch {
      sent = false;
    }
    if (this.session !== session) return false;
    if (!sent) {
      this.options.view.showError(
        'Gagal mengirim pesan ke chat. Salin manual lalu kirim.',
        text,
      );
      return false;
    }

    this.extensionSentCount += 1;
    this.lastSeen = null;
    this.options.view.clearError();
    return true;
  }

  private updateUserTurn(): void {
    const realUserCount = Math.max(
      0,
      this.safeUserMessageCount() - this.extensionSentCount,
    );
    if (realUserCount > this.lastRealUserCount) {
      this.lastRealUserCount = realUserCount;
      this.commandCount = 0;
      this.limitNotified = false;
    }
  }

  private safeUserMessageCount(): number {
    try {
      return Math.max(0, this.options.adapter.userMessageCount());
    } catch {
      return 0;
    }
  }

  private safeLastAssistantKey(): string | null {
    try {
      return this.options.adapter.lastAssistantMessage()?.key ?? null;
    } catch {
      return null;
    }
  }

  private setActiveStatus(): void {
    if (!this.active) return;
    const remaining = Math.max(0, this.maxCommands - this.commandCount);
    this.options.view.setStatus({
      phase: 'active',
      detail:
        remaining > 0
          ? `Vault aktif (${this.scope.length} dokumen dalam scope).`
          : 'Batas perintah untuk pesan pengguna ini tercapai.',
    });
  }
}
