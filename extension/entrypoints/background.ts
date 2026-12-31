import {
  isCommandName,
  parseResultMessage,
  type CallMessage,
  type CallResponse,
  type CommandName,
  type CommandParams,
  type ConfigState,
  type HelloMessage,
  type RuntimeMessage,
  type TestConnectionResult,
} from '../src/protocol';
import { daemonUrl, DEFAULT_PORT, errorMessage, isValidPort } from '../src/settings';

interface StoredConfig {
  token: string;
  port: number;
}

interface PendingCall {
  resolve: (result: CallResponse) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

const CONNECT_TIMEOUT_MS = 5000;
const CALL_TIMEOUT_MS = 15000;

export default defineBackground(() => {
  let cachedConfig: StoredConfig | null = null;
  let socket: WebSocket | null = null;
  let connecting: Promise<WebSocket> | null = null;
  let configGeneration = 0;
  let nextId = 1;
  const pending = new Map<number, PendingCall>();

  async function loadConfig(): Promise<StoredConfig> {
    if (cachedConfig) return cachedConfig;
    const data = await chrome.storage.local.get(['token', 'port']);
    const token = typeof data.token === 'string' ? data.token : '';
    const port =
      typeof data.port === 'number' && isValidPort(data.port) ? data.port : DEFAULT_PORT;
    cachedConfig = { token, port };
    return cachedConfig;
  }

  function rejectAllPending(message: string): void {
    for (const [id, entry] of pending) {
      clearTimeout(entry.timer);
      entry.reject(new Error(message));
      pending.delete(id);
    }
  }

  function closeSocket(): void {
    const current = socket;
    socket = null;
    if (!current) return;
    try {
      current.close(1000);
    } catch {
      // abaikan; koneksi sudah tidak bisa ditutup normal
    }
    rejectAllPending('Koneksi ke daemon Cortex ditutup.');
  }

  function handleSocketMessage(event: MessageEvent): void {
    let raw: unknown;
    try {
      raw = JSON.parse(String(event.data));
    } catch {
      return;
    }
    const result = parseResultMessage(raw);
    if (!result) return;
    const entry = pending.get(result.id);
    if (!entry) return;
    pending.delete(result.id);
    clearTimeout(entry.timer);
    entry.resolve({ ok: result.ok, text: result.text });
  }

  function handleSocketClosed(ws: WebSocket): void {
    // Socket lama yang sudah diganti tidak boleh menolak panggilan socket baru.
    if (socket !== ws) return;
    socket = null;
    rejectAllPending('Koneksi ke daemon Cortex terputus.');
  }

  async function openSocket(config: StoredConfig): Promise<WebSocket> {
    if (!config.token.trim()) {
      throw new Error('Token Cortex belum diisi di popup extension.');
    }
    if (socket && socket.readyState === WebSocket.OPEN) {
      return socket;
    }
    if (connecting) return connecting;

    const generation = configGeneration;
    const task = new Promise<WebSocket>((resolve, reject) => {
      let settled = false;
      let ws: WebSocket;
      try {
        ws = new WebSocket(daemonUrl(config.port));
      } catch {
        reject(new Error('Alamat daemon Cortex tidak valid.'));
        return;
      }

      const finishReject = (error: Error): void => {
        if (settled) return;
        settled = true;
        clearTimeout(connectTimer);
        reject(error);
      };

      const connectTimer = setTimeout(() => {
        try {
          ws.close();
        } catch {
          // abaikan
        }
        finishReject(new Error('Waktu koneksi ke daemon Cortex habis.'));
      }, CONNECT_TIMEOUT_MS);

      ws.addEventListener('open', () => {
        if (settled) return;
        settled = true;
        clearTimeout(connectTimer);

        if (generation !== configGeneration) {
          try {
            ws.close(1000);
          } catch {
            // abaikan
          }
          reject(new Error('Konfigurasi Cortex berubah saat menyambung.'));
          return;
        }

        socket = ws;
        const hello: HelloMessage = { type: 'hello', token: config.token };
        try {
          ws.send(JSON.stringify(hello));
        } catch {
          socket = null;
          try {
            ws.close();
          } catch {
            // abaikan
          }
          reject(new Error('Gagal mengirim token ke daemon Cortex.'));
          return;
        }
        resolve(ws);
      });

      ws.addEventListener('message', handleSocketMessage);
      ws.addEventListener('close', () => {
        if (!settled) {
          finishReject(
            new Error('Koneksi ke daemon Cortex ditolak atau terputus. Jalankan `cortex serve`.'),
          );
        }
        handleSocketClosed(ws);
      });
      ws.addEventListener('error', () => {
        if (!settled) {
          finishReject(
            new Error('Tidak bisa terhubung ke daemon Cortex. Jalankan `cortex serve`.'),
          );
        }
      });
    });

    connecting = task.finally(() => {
      connecting = null;
    });
    return connecting;
  }

  async function sendCall(
    command: CommandName,
    params: CommandParams,
    scope: string[],
  ): Promise<CallResponse> {
    const config = await loadConfig();
    const ws = await openSocket(config);
    const id = nextId++;
    return new Promise<CallResponse>((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error('Waktu tunggu balasan daemon Cortex habis.'));
      }, CALL_TIMEOUT_MS);

      pending.set(id, { resolve, reject, timer });

      const message: CallMessage = { type: 'call', id, command, params, scope };
      try {
        ws.send(JSON.stringify(message));
      } catch {
        clearTimeout(timer);
        pending.delete(id);
        reject(new Error('Gagal mengirim perintah ke daemon Cortex.'));
      }
    });
  }

  async function setConfig(message: {
    token?: string;
    port?: number;
  }): Promise<ConfigState> {
    const current = await loadConfig();
    const nextPort = message.port ?? current.port;
    if (!isValidPort(nextPort)) {
      throw new Error('Port harus berupa angka 1-65535.');
    }
    const nextToken =
      typeof message.token === 'string' ? message.token.trim() : current.token;
    if (typeof message.token === 'string' && nextToken.length === 0) {
      throw new Error('Token tidak boleh kosong.');
    }

    const next: StoredConfig = { token: nextToken, port: nextPort };
    await chrome.storage.local.set({ token: next.token, port: next.port });
    cachedConfig = next;
    configGeneration += 1;
    closeSocket();
    return { hasToken: next.token.length > 0, port: next.port };
  }

  async function testConnection(): Promise<TestConnectionResult> {
    try {
      const result = await sendCall('search_vault', { query: '' }, []);
      return result.ok ? { ok: true } : { ok: false, error: result.text };
    } catch (error) {
      return { ok: false, error: errorMessage(error) };
    }
  }

  function parseCallMessage(
    value: Record<string, unknown>,
  ): { command: CommandName; params: CommandParams; scope: string[] } | null {
    if (!isCommandName(value.command)) return null;
    if (typeof value.params !== 'object' || value.params === null || Array.isArray(value.params)) {
      return null;
    }
    if (!Array.isArray(value.scope) || !value.scope.every((item) => typeof item === 'string')) {
      return null;
    }
    return {
      command: value.command,
      params: value.params as CommandParams,
      scope: value.scope as string[],
    };
  }

  async function handleMessage(raw: unknown): Promise<unknown> {
    if (typeof raw !== 'object' || raw === null) return undefined;
    const message = raw as RuntimeMessage & Record<string, unknown>;

    switch (message.type) {
      case 'cortex:get_config': {
        const config = await loadConfig();
        return { hasToken: config.token.length > 0, port: config.port } satisfies ConfigState;
      }
      case 'cortex:set_config': {
        try {
          const state = await setConfig({ token: message.token, port: message.port });
          return { ok: true, state };
        } catch (error) {
          return { ok: false, error: errorMessage(error) };
        }
      }
      case 'cortex:test_connection':
        return testConnection();
      case 'cortex:ensure_connection': {
        try {
          const config = await loadConfig();
          await openSocket(config);
          return { ok: true } satisfies TestConnectionResult;
        } catch (error) {
          return { ok: false, error: errorMessage(error) } satisfies TestConnectionResult;
        }
      }
      case 'cortex:call': {
        const call = parseCallMessage(message as unknown as Record<string, unknown>);
        if (!call) return { ok: false, text: 'Permintaan call tidak valid.' } satisfies CallResponse;
        try {
          return await sendCall(call.command, call.params, call.scope);
        } catch (error) {
          return { ok: false, text: errorMessage(error) } satisfies CallResponse;
        }
      }
      default:
        return undefined;
    }
  }

  chrome.runtime.onMessage.addListener((raw: unknown, sender, sendResponse) => {
    if (sender.id !== chrome.runtime.id) return false;
    if (typeof raw !== 'object' || raw === null) return false;
    const type = (raw as { type?: unknown }).type;
    if (
      typeof type !== 'string' ||
      ![
        'cortex:get_config',
        'cortex:set_config',
        'cortex:test_connection',
        'cortex:ensure_connection',
        'cortex:call',
      ].includes(type)
    ) {
      return false;
    }
    void handleMessage(raw)
      .then((response) => {
        if (response !== undefined) sendResponse(response);
      })
      .catch((error: unknown) => {
        sendResponse({ ok: false, error: errorMessage(error) });
      });
    return true;
  });

  // Sapu sisa koneksi saat service worker dihentikan/dimuat ulang.
  chrome.runtime.onSuspend.addListener(() => {
    closeSocket();
  });
});
