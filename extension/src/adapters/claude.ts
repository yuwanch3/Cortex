import type { AssistantMessage, SiteAdapter } from './types';

const EDITOR_SELECTOR = '[data-testid="chat-input"][contenteditable="true"]';
const SEND_SELECTOR = 'button[data-testid="chat-input-send"]';
const STOP_SELECTOR = 'button[data-testid="chat-input-stop"]';
const ASSISTANT_SELECTOR = '[data-testid="assistant-message"]';
const STREAMING_SELECTOR =
  '[data-testid="assistant-message"][data-is-streaming="true"]';
const USER_SELECTOR = '[data-testid="user-message"]';

const SEND_ENABLE_TIMEOUT_MS = 2000;
const SEND_POLL_MS = 50;
const PASTE_SETTLE_MS = 30;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

function normalizeText(value: string): string {
  return value.replace(/[\s\u200b]+/g, '');
}

function selectEditorContents(editor: HTMLElement): void {
  const selection = window.getSelection();
  if (!selection) return;
  const range = document.createRange();
  range.selectNodeContents(editor);
  selection.removeAllRanges();
  selection.addRange(range);
}

function extractBlockLabel(pre: Element, code: Element | null): string {
  const group = pre.closest('[role="group"]');
  const chrome = group?.querySelector('[data-chrome]')?.textContent?.trim() ?? '';
  if (chrome) return chrome.toLowerCase();

  const classMatch = /(?:^|\s)language-([^\s]+)/.exec(code?.className ?? '');
  if (classMatch?.[1]) return classMatch[1].toLowerCase();

  const aria = group?.getAttribute('aria-label')?.trim() ?? '';
  const ariaMatch = /^(.+?)\s+code$/i.exec(aria);
  if (ariaMatch?.[1]) return ariaMatch[1].trim().toLowerCase();
  return '';
}

function dispatchPaste(editor: HTMLElement, text: string): void {
  try {
    const data = new DataTransfer();
    data.setData('text/plain', text);
    const event = new ClipboardEvent('paste', {
      bubbles: true,
      cancelable: true,
      clipboardData: data,
    });
    editor.dispatchEvent(event);
  } catch {
    // Lingkungan tanpa ClipboardEvent/DataTransfer (misalnya jsdom) atau event ditolak.
  }
}

/**
 * Adapter claude.ai berdasarkan atribut `data-testid` dan `data-turn-key`
 * dari halaman asli (docs/claude-selesai.html dan docs/claude-menjawab.html).
 */
export class ClaudeAdapter implements SiteAdapter {
  readonly id = 'claude' as const;
  readonly matches = ['https://claude.ai/*'];

  getEditor(): HTMLElement | null {
    return document.querySelector<HTMLElement>(EDITOR_SELECTOR);
  }

  async insertText(text: string): Promise<boolean> {
    const editor = this.getEditor();
    if (!editor) return false;

    editor.focus({ preventScroll: true });
    selectEditorContents(editor);

    let inserted = false;
    try {
      if (typeof document.execCommand === 'function') {
        inserted = document.execCommand('insertText', false, text);
      }
    } catch {
      inserted = false;
    }
    if (inserted && this.editorMatches(editor, text)) return true;

    // Fallback: event paste ke ProseMirror/Tiptap.
    selectEditorContents(editor);
    dispatchPaste(editor, text);
    await sleep(PASTE_SETTLE_MS);
    return this.editorMatches(editor, text);
  }

  async send(): Promise<boolean> {
    if (!document.querySelector(SEND_SELECTOR)) return false;

    const deadline = Date.now() + SEND_ENABLE_TIMEOUT_MS;
    for (;;) {
      const button = document.querySelector<HTMLButtonElement>(SEND_SELECTOR);
      if (button && !button.disabled) {
        button.click();
        return true;
      }
      if (Date.now() >= deadline) return false;
      await sleep(SEND_POLL_MS);
    }
  }

  isGenerating(): boolean {
    return (
      document.querySelector(STOP_SELECTOR) !== null ||
      document.querySelector(STREAMING_SELECTOR) !== null
    );
  }

  lastAssistantMessage(): AssistantMessage | null {
    const messages = Array.from(
      document.querySelectorAll<HTMLElement>(ASSISTANT_SELECTOR),
    );
    const message = messages[messages.length - 1];
    if (!message) return null;

    const key =
      message.getAttribute('data-turn-key') ?? `turn-${messages.length - 1}`;
    const content =
      message.querySelector<HTMLElement>('[data-reply-words]') ?? message;
    const text = content.textContent ?? '';
    const blocks = Array.from(message.querySelectorAll('pre')).map((pre) => {
      const code = pre.querySelector('code');
      return {
        label: extractBlockLabel(pre, code),
        text: (code ?? pre).textContent ?? '',
      };
    });

    return { key, text, blocks };
  }

  conversationKey(): string {
    return window.location.pathname || '/';
  }

  userMessageCount(): number {
    return document.querySelectorAll(USER_SELECTOR).length;
  }

  private editorMatches(editor: HTMLElement, text: string): boolean {
    const expected = normalizeText(text);
    const actual = normalizeText(editor.textContent ?? '');
    return expected.length > 0 && actual === expected;
  }
}
