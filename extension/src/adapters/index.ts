import type { SiteAdapter } from './types';
import { urlMatchesPattern } from './types';

/**
 * Daftar adapter yang dikenal. Adapter Claude ditambahkan setelah selector
 * diverifikasi pada halaman asli (lihat docs/decisions.md Tahap 3).
 */
export const ADAPTERS: SiteAdapter[] = [];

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
