export interface AssistantMessage {
  /** Identitas stabil giliran balasan AI ini (misalnya id elemen/urutan giliran). */
  key: string;
  /** Teks utuh balasan untuk deteksi perubahan dan debounce. */
  text: string;
  /** Teks utuh setiap blok kode pada balasan, sesuai urutan DOM. */
  blocks: string[];
}

/**
 * Antarmuka adapter situs. Logika loop, parser, dan protokol tidak tahu DOM.
 * `userMessageCount` mengembalikan jumlah pesan ber-peran pengguna di halaman;
 * loop memakainya untuk mendeteksi pesan pengguna baru di luar pesan extension.
 */
export interface SiteAdapter {
  id: 'claude' | 'chatgpt' | 'gemini';
  matches: string[];
  getEditor(): HTMLElement | null;
  insertText(text: string): Promise<boolean>;
  send(): Promise<boolean>;
  isGenerating(): boolean;
  lastAssistantMessage(): AssistantMessage | null;
  conversationKey(): string;
  userMessageCount(): number;
}

/** Cocokkan URL dengan pola `scheme://host/path*` sederhana yang dipakai adapter. */
export function urlMatchesPattern(url: string, pattern: string): boolean {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  const match = /^(https?):\/\/([^/]+)(\/.*)?$/.exec(pattern);
  if (!match) return false;
  const [, scheme, host, pathPattern = '/*'] = match;
  if (parsed.protocol !== `${scheme}:`) return false;
  if (parsed.hostname !== host) return false;
  const path = pathPattern.endsWith('*') ? pathPattern.slice(0, -1) : pathPattern;
  return parsed.pathname.startsWith(path);
}
