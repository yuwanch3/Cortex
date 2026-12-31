import { describe, expect, it, vi } from 'vitest';

import type { AssistantBlock, AssistantMessage, SiteAdapter } from '../src/adapters/types';
import { VaultLoop, type LoopStatus, type LoopView, type Transport } from '../src/loop';
import {
  COMMAND_FORMAT_MESSAGE,
  COMMAND_LIMIT_MESSAGE,
  formatParserError,
  formatResult,
  INSTRUCTION,
  MULTIPLE_COMMANDS_MESSAGE,
  type CallResult,
  type CommandName,
  type CommandParams,
} from '../src/protocol';

class FakeAdapter implements SiteAdapter {
  readonly id = 'claude' as const;
  readonly matches = ['https://claude.ai/*'];
  editor = '';
  generating = false;
  message: AssistantMessage | null = null;
  userMessages = 0;
  conversation = 'conv-1';
  insertFails = false;
  sendFails = false;
  readonly inserted: string[] = [];
  readonly sent: string[] = [];

  insertText = vi.fn(async (text: string): Promise<boolean> => {
    if (this.insertFails) return false;
    this.editor = text;
    this.inserted.push(text);
    return true;
  });

  send = vi.fn(async (): Promise<boolean> => {
    if (this.sendFails) return false;
    const text = this.editor;
    this.editor = '';
    this.sent.push(text);
    this.userMessages += 1;
    return true;
  });

  getEditor(): HTMLElement | null {
    return null;
  }

  isGenerating(): boolean {
    return this.generating;
  }

  lastAssistantMessage(): AssistantMessage | null {
    return this.message;
  }

  conversationKey(): string {
    return this.conversation;
  }

  userMessageCount(): number {
    return this.userMessages;
  }

  reply(key: string, ...blocks: Array<string | AssistantBlock>): void {
    const normalized: AssistantBlock[] = blocks.map((block) =>
      typeof block === 'string' ? { label: '', text: block } : block,
    );
    this.message = {
      key,
      text: normalized.map((block) => block.text).join('\n'),
      blocks: normalized,
    };
  }
}

class FakeTransport implements Transport {
  readonly calls: Array<{ command: CommandName; params: CommandParams; scope: string[] }> = [];
  readonly results: Array<CallResult | Error | Promise<CallResult>> = [];

  call = vi.fn(
    async (command: CommandName, params: CommandParams, scope: string[]): Promise<CallResult> => {
      this.calls.push({ command, params, scope });
      const next = this.results.shift();
      if (next === undefined) throw new Error('tidak ada hasil palsu');
      if (next instanceof Error) throw next;
      return next;
    },
  );
}

class FakeView implements LoopView {
  readonly statuses: LoopStatus[] = [];
  readonly errors: Array<{ message: string; copyText: string }> = [];
  cleared = 0;

  setStatus(status: LoopStatus): void {
    this.statuses.push(status);
  }

  showError(message: string, copyText: string): void {
    this.errors.push({ message, copyText });
  }

  clearError(): void {
    this.cleared += 1;
  }

  get lastStatus(): LoopStatus | undefined {
    return this.statuses[this.statuses.length - 1];
  }
}

interface Context {
  adapter: FakeAdapter;
  transport: FakeTransport;
  view: FakeView;
  loop: VaultLoop;
  advance(ms: number): void;
}

function setup(options?: { stableMs?: number; maxCommands?: number }): Context {
  const adapter = new FakeAdapter();
  const transport = new FakeTransport();
  const view = new FakeView();
  let now = 0;
  const loop = new VaultLoop({
    adapter,
    transport,
    view,
    instruction: INSTRUCTION,
    stableMs: options?.stableMs ?? 800,
    maxCommands: options?.maxCommands ?? 5,
    now: () => now,
  });
  return {
    adapter,
    transport,
    view,
    loop,
    advance(ms: number) {
      now += ms;
    },
  };
}

async function flush(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

async function activate(ctx: Context, scope: string[] = ['stack-react']): Promise<void> {
  const sentBefore = ctx.adapter.sent.length;
  const userMessagesBefore = ctx.adapter.userMessages;
  const result = await ctx.loop.activate(scope);
  expect(result).toEqual({ ok: true, message: 'Vault aktif.' });
  expect(ctx.adapter.sent.slice(sentBefore)).toEqual([INSTRUCTION]);
  expect(ctx.adapter.userMessages).toBe(userMessagesBefore + 1);
}

/** Tandai pesan AI stabil lalu jalankan tick sehingga perintah mulai dieksekusi. */
async function stableTick(
  ctx: Context,
  block: string | AssistantBlock,
  key: string,
): Promise<void> {
  ctx.adapter.reply(key, block);
  ctx.loop.tick();
  ctx.advance(ctx.loop ? 800 : 0);
  ctx.loop.tick();
  await flush();
}

async function runCommand(
  ctx: Context,
  key: string,
  block: string | AssistantBlock,
  result: CallResult,
): Promise<void> {
  ctx.adapter.reply(key, block);
  ctx.loop.tick();
  ctx.advance(800);
  ctx.transport.results.push(result);
  ctx.loop.tick();
  await flush();
}

const READ_STACK = '{"command":"read_context","id":"stack-react"}';

describe('VaultLoop.activate', () => {
  it('menyisipkan instruksi awal lalu mengirimnya', async () => {
    const ctx = setup();
    await activate(ctx);
    expect(ctx.loop.isActive()).toBe(true);
    expect(ctx.loop.getScope()).toEqual(['stack-react']);
    expect(ctx.adapter.sent[0]).toBe(INSTRUCTION);
    expect(ctx.view.lastStatus?.phase).toBe('active');
    expect(ctx.view.errors).toHaveLength(0);
  });

  it('gagal mengetik instruksi → error dengan teks salinan, tanpa mengirim', async () => {
    const ctx = setup();
    ctx.adapter.insertFails = true;
    const result = await ctx.loop.activate(['stack-react']);
    expect(result.ok).toBe(false);
    expect(ctx.loop.isActive()).toBe(false);
    expect(ctx.adapter.sent).toHaveLength(0);
    expect(ctx.view.errors).toHaveLength(1);
    expect(ctx.view.errors[0]!.copyText).toBe(INSTRUCTION);
    expect(ctx.view.lastStatus?.phase).toBe('stopped');
  });

  it('gagal mengirim instruksi → error dengan teks salinan', async () => {
    const ctx = setup();
    ctx.adapter.sendFails = true;
    const result = await ctx.loop.activate(['stack-react']);
    expect(result.ok).toBe(false);
    expect(ctx.loop.isActive()).toBe(false);
    expect(ctx.adapter.sent).toHaveLength(0);
    expect(ctx.adapter.userMessages).toBe(0);
    expect(ctx.view.errors[0]!.copyText).toBe(INSTRUCTION);
  });
});

describe('VaultLoop.tick', () => {
  it('menjalankan satu perintah setelah stabil dan mengirim hasil terformat sekali saja', async () => {
    const ctx = setup();
    await activate(ctx);

    const block = '{"command":"search_vault","query":"react"}';
    ctx.adapter.reply('a1', block);
    ctx.loop.tick();
    ctx.advance(400);
    ctx.loop.tick();
    expect(ctx.transport.calls).toHaveLength(0);

    ctx.advance(400);
    ctx.transport.results.push({ ok: true, text: '- stack-react — Aturan Stack React: Pakai [React].' });
    ctx.loop.tick();
    await flush();

    expect(ctx.transport.calls).toEqual([
      { command: 'search_vault', params: { query: 'react' }, scope: ['stack-react'] },
    ]);
    expect(ctx.adapter.sent).toHaveLength(2);
    expect(ctx.adapter.sent[1]).toBe(
      formatResult('search_vault', true, '- stack-react — Aturan Stack React: Pakai [React].'),
    );
    expect(ctx.adapter.editor).toBe('');
    expect(ctx.view.errors).toHaveLength(0);
    expect(ctx.adapter.userMessages).toBe(2);

    // Pesan yang sama tidak dieksekusi lagi.
    ctx.advance(800);
    ctx.loop.tick();
    ctx.advance(800);
    ctx.loop.tick();
    await flush();
    expect(ctx.transport.calls).toHaveLength(1);
    expect(ctx.adapter.sent).toHaveLength(2);
  });

  it('tidak menjalankan apa pun saat AI masih menghasilkan atau teks belum stabil', async () => {
    const ctx = setup();
    await activate(ctx);

    ctx.adapter.reply('a1', READ_STACK);
    ctx.adapter.generating = true;
    ctx.loop.tick();
    ctx.advance(1000);
    ctx.loop.tick();
    expect(ctx.transport.calls).toHaveLength(0);

    ctx.adapter.generating = false;
    ctx.loop.tick();
    ctx.advance(400);
    // Teks berubah (masih streaming) → debounce dimulai ulang.
    ctx.adapter.reply('a1', READ_STACK + ' ');
    ctx.loop.tick();
    ctx.advance(400);
    ctx.loop.tick();
    expect(ctx.transport.calls).toHaveLength(0);

    ctx.advance(400);
    ctx.transport.results.push({ ok: true, text: 'isi' });
    ctx.loop.tick();
    await flush();
    expect(ctx.transport.calls).toHaveLength(1);
    expect(ctx.adapter.sent[1]).toBe(formatResult('read_context', true, 'isi'));
  });

  it('prosa tanpa perintah dan JSON rusak diabaikan', async () => {
    const ctx = setup();
    await activate(ctx);
    ctx.adapter.reply('a1', 'Ini jawaban biasa.', '{"command":');
    ctx.loop.tick();
    ctx.advance(800);
    ctx.loop.tick();
    await flush();
    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(1);
    expect(ctx.view.errors).toHaveLength(0);
  });

  it('lebih dari satu perintah → error terkirim ke AI, tidak ada yang dieksekusi', async () => {
    const ctx = setup();
    await activate(ctx);
    ctx.adapter.reply(
      'a1',
      '{"command":"search_vault","query":"react"}',
      '{"command":"read_context","id":"rahasia"}',
    );
    ctx.loop.tick();
    ctx.advance(800);
    ctx.loop.tick();
    await flush();

    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(2);
    expect(ctx.adapter.sent[1]).toBe(formatParserError(MULTIPLE_COMMANDS_MESSAGE));

    // Tidak dikirim ulang untuk pesan yang sama.
    ctx.advance(800);
    ctx.loop.tick();
    ctx.advance(800);
    ctx.loop.tick();
    await flush();
    expect(ctx.adapter.sent).toHaveLength(2);
  });

  it('perintah tidak dikenal → error terkirim tanpa memanggil daemon', async () => {
    const ctx = setup();
    await activate(ctx);
    await stableTick(ctx, '{"command":"run_shell","cmd":"whoami"}', 'a1');
    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent[1]).toBe(formatParserError('Perintah tidak dikenal: run_shell.'));
  });

  it('JSON dengan nama perintah sebagai key → error format terkirim ke AI, tidak dieksekusi', async () => {
    const ctx = setup();
    await activate(ctx);
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a1');

    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(2);
    expect(ctx.adapter.sent[1]).toBe(formatParserError(COMMAND_FORMAT_MESSAGE));
    expect(ctx.adapter.sent[1]).toContain('{"command":"read_context","id":"..."}');

    // Error yang sama tidak dikirim ulang untuk giliran yang sama.
    ctx.advance(800);
    ctx.loop.tick();
    await flush();
    expect(ctx.adapter.sent).toHaveLength(2);
  });

  it('blok berlabel cortex yang rusak → error format terkirim ke AI, tidak dieksekusi', async () => {
    const ctx = setup();
    await activate(ctx);
    await stableTick(ctx, { label: 'cortex', text: 'bukan JSON' }, 'a1');

    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(2);
    expect(ctx.adapter.sent[1]).toBe(formatParserError(COMMAND_FORMAT_MESSAGE));
  });

  it('blok berlabel cortex dengan JSON valid tetap dijalankan', async () => {
    const ctx = setup();
    await activate(ctx);
    await runCommand(ctx, 'a1', { label: 'cortex', text: READ_STACK }, { ok: true, text: 'isi' });

    expect(ctx.transport.calls).toHaveLength(1);
    expect(ctx.adapter.sent[1]).toBe(formatResult('read_context', true, 'isi'));
  });

  it('error dari daemon diteruskan sebagai result error satu baris', async () => {
    const ctx = setup();
    await activate(ctx);
    await runCommand(ctx, 'a1', '{"command":"read_context","id":"rahasia"}', {
      ok: false,
      text: 'akses ditolak: "rahasia" di luar scope',
    });
    expect(ctx.adapter.sent[1]).toBe(
      formatResult('read_context', false, 'akses ditolak: "rahasia" di luar scope'),
    );
    expect(ctx.view.errors).toHaveLength(0);
  });

  it('gagal menghubungi daemon dikirim sebagai result error, bukan exception', async () => {
    const ctx = setup();
    await activate(ctx);
    ctx.adapter.reply('a1', READ_STACK);
    ctx.loop.tick();
    ctx.advance(800);
    ctx.transport.results.push(new Error('koneksi putus\nlagi'));
    ctx.loop.tick();
    await flush();

    expect(ctx.adapter.sent[1]).toBe(
      formatResult('read_context', false, 'Gagal menghubungi daemon Cortex: koneksi putus lagi'),
    );
    expect(ctx.view.errors).toHaveLength(0);
  });

  it('save_memory meneruskan parameter dan scope ke transport', async () => {
    const ctx = setup();
    await activate(ctx, ['stack-react', 'snapback']);
    await runCommand(
      ctx,
      'a1',
      '{"command":"save_memory","title":"Keputusan","content":"Pakai SQLite.","project":"snapback"}',
      { ok: true, text: 'Masuk Inbox, menunggu persetujuan (id: 123-abcdef12)' },
    );
    expect(ctx.transport.calls[0]).toEqual({
      command: 'save_memory',
      params: { title: 'Keputusan', content: 'Pakai SQLite.', project: 'snapback' },
      scope: ['stack-react', 'snapback'],
    });
    expect(ctx.adapter.sent[1]).toBe(
      formatResult(
        'save_memory',
        true,
        'Masuk Inbox, menunggu persetujuan (id: 123-abcdef12)',
      ),
    );
  });

  it('kunci deduplikasi memakai percakapan + giliran + isi', async () => {
    const ctx = setup();
    await activate(ctx);
    const block = '{"command":"search_vault","query":"react"}';

    await runCommand(ctx, 'a1', block, { ok: true, text: 'satu' });
    expect(ctx.transport.calls).toHaveLength(1);

    // Giliran sama, percakapan sama → tidak dieksekusi lagi.
    await runCommand(ctx, 'a1', block, { ok: true, text: 'dua' });
    expect(ctx.transport.calls).toHaveLength(1);

    // Percakapan berbeda, giliran dan isi sama → dieksekusi.
    ctx.adapter.conversation = 'conv-2';
    await runCommand(ctx, 'a1', block, { ok: true, text: 'tiga' });
    expect(ctx.transport.calls).toHaveLength(2);

    // Giliran berbeda, percakapan sama → dieksekusi.
    await runCommand(ctx, 'a2', block, { ok: true, text: 'empat' });
    expect(ctx.transport.calls).toHaveLength(3);
  });

  it('gagal mengetik hasil → error ditampilkan dengan teks salinan dan tidak dikirim', async () => {
    const ctx = setup();
    await activate(ctx);
    ctx.adapter.insertFails = true;
    await runCommand(ctx, 'a1', READ_STACK, { ok: true, text: 'isi dokumen' });
    const expected = formatResult('read_context', true, 'isi dokumen');
    expect(ctx.adapter.sent).toHaveLength(1);
    expect(ctx.view.errors).toHaveLength(1);
    expect(ctx.view.errors[0]!.copyText).toBe(expected);
  });

  it('gagal mengirim hasil → error ditampilkan dengan teks salinan', async () => {
    const ctx = setup();
    await activate(ctx);
    ctx.adapter.sendFails = true;
    await runCommand(ctx, 'a1', READ_STACK, { ok: true, text: 'isi dokumen' });
    const expected = formatResult('read_context', true, 'isi dokumen');
    expect(ctx.adapter.sent).toHaveLength(1);
    expect(ctx.adapter.userMessages).toBe(1);
    expect(ctx.view.errors).toHaveLength(1);
    expect(ctx.view.errors[0]!.copyText).toBe(expected);
    expect(ctx.adapter.editor).toBe(expected);
  });
});

describe('batas perintah dan Stop', () => {
  it('maksimal 5 perintah berturut-turut per pesan pengguna, reset saat pengguna mengirim pesan baru', async () => {
    const ctx = setup();
    await activate(ctx);

    for (let index = 1; index <= 5; index += 1) {
      await runCommand(ctx, `a${index}`, READ_STACK, { ok: true, text: `isi ${index}` });
    }
    expect(ctx.transport.calls).toHaveLength(5);
    expect(ctx.adapter.sent).toHaveLength(6);
    expect(ctx.adapter.userMessages).toBe(6);

    // Perintah ke-6 → error batas dikirim, tidak dieksekusi.
    await stableTick(ctx, READ_STACK, 'a6');
    expect(ctx.transport.calls).toHaveLength(5);
    expect(ctx.adapter.sent).toHaveLength(7);
    expect(ctx.adapter.sent[6]).toBe(formatResult('read_context', false, COMMAND_LIMIT_MESSAGE));

    // Perintah ke-7 untuk pesan pengguna yang sama → tidak dibalas lagi.
    await stableTick(ctx, READ_STACK, 'a7');
    expect(ctx.transport.calls).toHaveLength(5);
    expect(ctx.adapter.sent).toHaveLength(7);

    // Pengguna mengirim pesan baru → hitungan reset.
    ctx.adapter.userMessages += 1;
    await runCommand(ctx, 'a8', READ_STACK, { ok: true, text: 'isi baru' });
    expect(ctx.transport.calls).toHaveLength(6);
    expect(ctx.adapter.sent).toHaveLength(8);
    expect(ctx.adapter.sent[7]).toBe(formatResult('read_context', true, 'isi baru'));

    // Pesan-pesan hasil dari extension tidak dihitung sebagai pesan pengguna.
    expect(ctx.adapter.userMessages).toBe(9);
  });

  it('balasan salah format berturut-turut dihitung ke batas 5 perintah per pesan pengguna', async () => {
    const ctx = setup();
    await activate(ctx);

    for (let index = 1; index <= 5; index += 1) {
      await stableTick(ctx, '{"search_vault":{"query":"tes"}}', `a${index}`);
    }
    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(6);
    for (let index = 1; index <= 5; index += 1) {
      expect(ctx.adapter.sent[index]).toBe(formatParserError(COMMAND_FORMAT_MESSAGE));
    }

    // Balasan salah format ke-6 → pesan batas dikirim sekali, bukan error format.
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a6');
    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(7);
    expect(ctx.adapter.sent[6]).toBe(formatParserError(COMMAND_LIMIT_MESSAGE));

    // Ke-7 untuk pesan pengguna yang sama → tidak dibalas lagi.
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a7');
    expect(ctx.adapter.sent).toHaveLength(7);

    // Pengguna mengirim pesan baru → hitungan reset.
    ctx.adapter.userMessages += 1;
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a8');
    expect(ctx.adapter.sent).toHaveLength(8);
    expect(ctx.adapter.sent[7]).toBe(formatParserError(COMMAND_FORMAT_MESSAGE));
  });

  it('error parser dan perintah berhasil berbagi kuota 5 per pesan pengguna', async () => {
    const ctx = setup();
    await activate(ctx);

    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a1');
    await runCommand(ctx, 'a2', READ_STACK, { ok: true, text: 'satu' });
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a3');
    await runCommand(ctx, 'a4', READ_STACK, { ok: true, text: 'dua' });
    await stableTick(ctx, '{"search_vault":{"query":"tes"}}', 'a5');
    expect(ctx.transport.calls).toHaveLength(2);
    expect(ctx.adapter.sent).toHaveLength(6);

    await runCommand(ctx, 'a6', READ_STACK, { ok: true, text: 'tidak jalan' });
    expect(ctx.transport.calls).toHaveLength(2);
    expect(ctx.adapter.sent).toHaveLength(7);
    expect(ctx.adapter.sent[6]).toBe(
      formatResult('read_context', false, COMMAND_LIMIT_MESSAGE),
    );
  });

  it('Stop mengabaikan hasil panggilan yang masih berjalan dan menghentikan loop', async () => {
    const ctx = setup();
    await activate(ctx);

    ctx.adapter.reply('a1', READ_STACK);
    ctx.loop.tick();
    ctx.advance(800);

    let resolveCall!: (result: CallResult) => void;
    const deferred = new Promise<CallResult>((resolve) => {
      resolveCall = resolve;
    });
    ctx.transport.results.push(deferred);
    ctx.loop.tick();
    await flush();
    expect(ctx.transport.calls).toHaveLength(1);

    ctx.loop.deactivate();
    expect(ctx.loop.isActive()).toBe(false);
    expect(ctx.loop.getScope()).toEqual([]);
    expect(ctx.view.lastStatus?.phase).toBe('stopped');

    resolveCall({ ok: true, text: 'terlambat' });
    await flush();
    expect(ctx.adapter.sent).toHaveLength(1);

    ctx.advance(1600);
    ctx.loop.tick();
    await flush();
    expect(ctx.adapter.sent).toHaveLength(1);
    expect(ctx.transport.calls).toHaveLength(1);
  });

  it('aktivasi ulang memproses balasan baru', async () => {
    const ctx = setup();
    await activate(ctx);
    await runCommand(ctx, 'a1', READ_STACK, { ok: true, text: 'pertama' });
    expect(ctx.transport.calls).toHaveLength(1);

    ctx.loop.deactivate();
    await activate(ctx);
    await runCommand(ctx, 'a2', READ_STACK, { ok: true, text: 'kedua' });
    expect(ctx.transport.calls).toHaveLength(2);
    expect(ctx.adapter.sent[ctx.adapter.sent.length - 1]).toBe(
      formatResult('read_context', true, 'kedua'),
    );
  });

  it('mengabaikan balasan AI yang sudah ada sebelum aktivasi', async () => {
    const ctx = setup();
    ctx.adapter.reply('lama', READ_STACK);
    await activate(ctx);

    // Balasan lama tetap terakhir sampai Claude membalas instruksi aktivasi.
    await stableTick(ctx, READ_STACK, 'lama');
    expect(ctx.transport.calls).toHaveLength(0);
    expect(ctx.adapter.sent).toHaveLength(1);

    await runCommand(ctx, 'baru', READ_STACK, { ok: true, text: 'isi baru' });
    expect(ctx.transport.calls).toHaveLength(1);
    expect(ctx.adapter.sent[1]).toBe(formatResult('read_context', true, 'isi baru'));
  });
});
