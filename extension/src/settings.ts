export const DEFAULT_PORT = 17890;

/** Aturan id dokumen sama dengan vault-core: huruf kecil, angka, '-', 1-64 karakter. */
export function isValidDocumentId(id: string): boolean {
  return /^[a-z0-9-]{1,64}$/.test(id);
}

export interface ScopeParse {
  ids: string[];
  invalid: string[];
}

/** Memecah input scope (koma, spasi, baris baru) lalu memvalidasi tiap id. */
export function parseScopeInput(input: string): ScopeParse {
  const tokens = input
    .split(/[\s,;]+/)
    .map((token) => token.trim())
    .filter((token) => token.length > 0);

  const ids: string[] = [];
  const invalid: string[] = [];
  const seen = new Set<string>();

  for (const token of tokens) {
    if (!isValidDocumentId(token)) {
      if (!invalid.includes(token)) invalid.push(token);
      continue;
    }
    if (!seen.has(token)) {
      seen.add(token);
      ids.push(token);
    }
  }

  return { ids, invalid };
}

export function isValidPort(port: number): boolean {
  return Number.isInteger(port) && port >= 1 && port <= 65535;
}

export function parsePortInput(input: string): number | null {
  const trimmed = input.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const value = Number(trimmed);
  return isValidPort(value) ? value : null;
}

export function daemonUrl(port: number): string {
  return `ws://127.0.0.1:${port}`;
}

/** Karakter aman untuk clipboard/HTML; tidak ada sanitasi khusus diperlukan. */
export function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message.trim().length > 0) {
    return error.message.replace(/\s+/g, ' ').trim();
  }
  return 'kesalahan tidak diketahui';
}
