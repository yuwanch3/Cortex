// @vitest-environment jsdom
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { ClaudeAdapter } from '../src/adapters/claude';
import { findAdapter } from '../src/adapters';
import { parseCommandBlocks } from '../src/parser';

const FIXTURES_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  'fixtures',
);

function loadFixture(name: 'claude-selesai' | 'claude-menjawab'): void {
  const html = fs.readFileSync(path.join(FIXTURES_DIR, `${name}.html`), 'utf8');
  document.open();
  document.write(html);
  document.close();
  window.history.replaceState({}, '', '/chat/test');
}

function editor(): HTMLElement {
  const element = document.querySelector<HTMLElement>('[data-testid="chat-input"]');
  if (!element) throw new Error('editor tidak ditemukan di fixture');
  return element;
}

function sendButton(): HTMLButtonElement {
  const button = document.querySelector<HTMLButtonElement>(
    'button[data-testid="chat-input-send"]',
  );
  if (!button) throw new Error('tombol kirim tidak ditemukan di fixture');
  return button;
}

function stubExecCommand(
  handler: (command: string, value: string) => boolean,
): Array<{ command: string; value: string }> {
  const calls: Array<{ command: string; value: string }> = [];
  Object.defineProperty(document, 'execCommand', {
    configurable: true,
    writable: true,
    value: (command: string, _showUi: boolean, value: string) => {
      calls.push({ command, value });
      return handler(command, value);
    },
  });
  return calls;
}

const originalExecCommand = Object.getOwnPropertyDescriptor(document, 'execCommand');

afterEach(() => {
  if (originalExecCommand) {
    Object.defineProperty(document, 'execCommand', originalExecCommand);
  } else {
    delete (document as unknown as { execCommand?: unknown }).execCommand;
  }
});

describe('ClaudeAdapter', () => {
  const adapter = new ClaudeAdapter();

  beforeEach(() => {
    loadFixture('claude-selesai');
  });

  it('terdaftar di registry untuk URL claude.ai', () => {
    expect(findAdapter('https://claude.ai/chat/abc')).toBeInstanceOf(ClaudeAdapter);
    expect(findAdapter('https://chatgpt.com/')).toBeNull();
  });

  it('mengenali editor, tombol, dan kunci percakapan', () => {
    expect(adapter.id).toBe('claude');
    expect(adapter.matches).toEqual(['https://claude.ai/*']);
    expect(adapter.getEditor()).toBe(editor());
    expect(adapter.conversationKey()).toBe('/chat/test');
    expect(adapter.userMessageCount()).toBe(1);
  });

  it('mengekstrak balasan AI terakhir beserta blok kode utuh', () => {
    const message = adapter.lastAssistantMessage();
    expect(message).not.toBeNull();
    expect(message!.key).toBe('f2ca4b4b-06b5-4927-a52d-2edd4357f338-hub-reply');
    expect(message!.blocks).toEqual([
      { label: 'json', text: '{"command":"search_vault","query":"tes"}' },
    ]);
    expect(parseCommandBlocks(message!.blocks)).toEqual({
      kind: 'command',
      command: { command: 'search_vault', params: { query: 'tes' } },
    });
    // Teks diambil dari isi balasan, bukan label tombol atau waktu relatif.
    expect(message!.text).toContain('search_vault');
    expect(message!.text).not.toContain('2 minutes ago');
    expect(message!.text).not.toContain('Claude responded');
  });

  it('mengumpulkan semua blok kode beserta label berurutan', () => {
    const assistant = document.querySelector('[data-testid="assistant-message"]')!;
    const group = document.createElement('div');
    group.setAttribute('role', 'group');
    group.setAttribute('aria-label', 'cortex code');
    const chrome = document.createElement('div');
    chrome.setAttribute('data-chrome', '');
    chrome.textContent = 'cortex';
    const extra = document.createElement('pre');
    const extraCode = document.createElement('code');
    extraCode.className = 'language-cortex';
    extraCode.textContent = 'const x = 1;';
    extra.append(extraCode);
    group.append(chrome, extra);
    assistant.append(group);

    expect(adapter.lastAssistantMessage()!.blocks).toEqual([
      { label: 'json', text: '{"command":"search_vault","query":"tes"}' },
      { label: 'cortex', text: 'const x = 1;' },
    ]);
  });

  it('mengenali label cortex dan fallback label dari class/aria', () => {
    const group = document.querySelector('[role="group"]')!;
    const chrome = group.querySelector('[data-chrome]')!;
    const code = group.querySelector('code')!;
    chrome.textContent = 'cortex';
    code.className = 'language-cortex';
    expect(adapter.lastAssistantMessage()!.blocks[0]).toEqual({
      label: 'cortex',
      text: '{"command":"search_vault","query":"tes"}',
    });

    chrome.remove();
    expect(adapter.lastAssistantMessage()!.blocks[0]!.label).toBe('cortex');

    code.className = '';
    expect(adapter.lastAssistantMessage()!.blocks[0]!.label).toBe('json');
    group.setAttribute('aria-label', 'cortex code');
    expect(adapter.lastAssistantMessage()!.blocks[0]!.label).toBe('cortex');
  });

  it('memakai indeks sebagai fallback key jika data-turn-key tidak ada', () => {
    document
      .querySelector('[data-testid="assistant-message"]')!
      .removeAttribute('data-turn-key');
    expect(adapter.lastAssistantMessage()!.key).toBe('turn-0');
  });

  it('tidak menganggap AI sedang menghasilkan saat stop tidak ada', () => {
    expect(adapter.isGenerating()).toBe(false);
  });

  it('mengetik teks lalu mengirim lewat tombol yang sama', async () => {
    const calls = stubExecCommand((command, value) => {
      if (command !== 'insertText' || typeof value !== 'string') return false;
      const target = editor();
      target.innerHTML = '';
      const paragraph = document.createElement('p');
      paragraph.textContent = value;
      target.append(paragraph);
      sendButton().removeAttribute('disabled');
      return true;
    });

    const text = 'Halo dari Cortex.\nBaris kedua.';
    expect(await adapter.insertText(text)).toBe(true);
    expect(calls).toEqual([{ command: 'insertText', value: text }]);
    expect(editor().textContent).toContain('Halo dari Cortex.');

    let clicked = 0;
    sendButton().addEventListener('click', (event) => {
      clicked += 1;
      event.preventDefault();
    });
    expect(await adapter.send()).toBe(true);
    expect(clicked).toBe(1);
  });

  it('menunggu tombol kirim aktif sebelum mengirim', async () => {
    setTimeout(() => {
      sendButton().removeAttribute('disabled');
    }, 20);
    let clicked = 0;
    sendButton().addEventListener('click', (event) => {
      clicked += 1;
      event.preventDefault();
    });

    expect(await adapter.send()).toBe(true);
    expect(clicked).toBe(1);
  });

  it('gagal mengetik saat editor tidak ada', async () => {
    editor().remove();
    expect(adapter.getEditor()).toBeNull();
    expect(await adapter.insertText('apa saja')).toBe(false);
  });

  it('gagal mengetik saat execCommand dan paste tidak mengubah editor', async () => {
    stubExecCommand(() => false);
    expect(await adapter.insertText('apa saja')).toBe(false);
    expect(editor().textContent).toBe('');
  });

  it('gagal mengirim saat tombol kirim tidak ada', async () => {
    sendButton().remove();
    expect(await adapter.send()).toBe(false);
  });
});

describe('ClaudeAdapter saat AI menjawab', () => {
  const adapter = new ClaudeAdapter();

  beforeEach(() => {
    loadFixture('claude-menjawab');
  });

  it('mendeteksi AI sedang menghasilkan lewat tombol stop/streaming', () => {
    expect(adapter.isGenerating()).toBe(true);
    expect(document.querySelector('[data-testid="chat-input-stop"]')).not.toBeNull();
    expect(
      document.querySelector('[data-testid="assistant-message"][data-is-streaming="true"]'),
    ).not.toBeNull();
  });

  it('menghitung pesan pengguna dan mengambil balasan terakhir yang sedang streaming', () => {
    expect(adapter.userMessageCount()).toBe(2);
    const message = adapter.lastAssistantMessage();
    expect(message).not.toBeNull();
    expect(message!.key).toBe('553a70bc-e018-4986-bb73-f0a2da599c9e-hub-reply');
    expect(message!.blocks).toEqual([]);
  });

  it('isGenerating tetap benar walau hanya atribut streaming yang tersedia', () => {
    document.querySelector('[data-testid="chat-input-stop"]')!.remove();
    expect(adapter.isGenerating()).toBe(true);
  });

  it('isGenerating tetap benar walau hanya tombol stop yang tersedia', () => {
    document
      .querySelector('[data-testid="assistant-message"][data-is-streaming="true"]')!
      .setAttribute('data-is-streaming', 'false');
    expect(adapter.isGenerating()).toBe(true);
  });
});
