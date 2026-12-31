import { ClaudeAdapter } from './claude';
import type { SiteAdapter } from './types';
import { urlMatchesPattern } from './types';

export const ADAPTERS: SiteAdapter[] = [new ClaudeAdapter()];

/** Memilih adapter pertama yang pola URL-nya cocok dengan halaman saat ini. */
export function findAdapter(
  url: string,
  adapters: readonly SiteAdapter[] = ADAPTERS,
): SiteAdapter | null {
  for (const adapter of adapters) {
    if (adapter.matches.some((pattern) => urlMatchesPattern(url, pattern))) {
      return adapter;
    }
  }
  return null;
}
