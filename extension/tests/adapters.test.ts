import { describe, expect, it } from 'vitest';

import { findAdapter } from '../src/adapters';
import type { SiteAdapter } from '../src/adapters/types';

function fakeAdapter(id: SiteAdapter['id'], matches: string[]): SiteAdapter {
  return {
    id,
    matches,
    getEditor: () => null,
    insertText: async () => false,
    send: async () => false,
    isGenerating: () => false,
    lastAssistantMessage: () => null,
    conversationKey: () => 'navigasi',
    userMessageCount: () => 0,
  };
}

describe('findAdapter', () => {
  const claude = fakeAdapter('claude', ['https://claude.ai/*']);
  const chatgpt = fakeAdapter('chatgpt', ['https://chatgpt.com/*']);

  it('memilih adapter pertama yang cocok dengan URL', () => {
    expect(findAdapter('https://claude.ai/chat/abc', [claude, chatgpt])).toBe(claude);
    expect(findAdapter('https://chatgpt.com/c/123', [claude, chatgpt])).toBe(chatgpt);
  });

  it('tidak memilih adapter untuk URL lain atau host mirip', () => {
    expect(findAdapter('https://example.com/', [claude, chatgpt])).toBeNull();
    expect(findAdapter('https://claude.ai.evil.test/chat', [claude, chatgpt])).toBeNull();
    expect(findAdapter('bukan url', [claude, chatgpt])).toBeNull();
  });

  it('daftar kosong → null', () => {
    expect(findAdapter('https://claude.ai/chat', [])).toBeNull();
  });
});
