import { describe, expect, it } from 'vitest';

import {
  daemonUrl,
  DEFAULT_PORT,
  errorMessage,
  isValidDocumentId,
  isValidPort,
  parsePortInput,
  parseScopeInput,
} from '../src/settings';
import { urlMatchesPattern } from '../src/adapters/types';

describe('scope', () => {
  it('memecah koma/spasi/baris baru, dedupe, dan melaporkan id tidak valid', () => {
    expect(parseScopeInput('stack-react, snapback\nstack-react; Gaya_Santai ../evil  stack-react')).toEqual({
      ids: ['stack-react', 'snapback'],
      invalid: ['Gaya_Santai', '../evil'],
    });
  });

  it('input kosong menghasilkan daftar kosong', () => {
    expect(parseScopeInput('  , \n ')).toEqual({ ids: [], invalid: [] });
  });

  it('validasi id dokumen sesuai vault-core', () => {
    expect(isValidDocumentId('stack-react')).toBe(true);
    expect(isValidDocumentId('a')).toBe(true);
    expect(isValidDocumentId('a'.repeat(64))).toBe(true);
    expect(isValidDocumentId('a'.repeat(65))).toBe(false);
    expect(isValidDocumentId('')).toBe(false);
    expect(isValidDocumentId('Stack')).toBe(false);
    expect(isValidDocumentId('a/b')).toBe(false);
    expect(isValidDocumentId('a b')).toBe(false);
  });
});

describe('port dan url', () => {
  it('default port dan url daemon', () => {
    expect(DEFAULT_PORT).toBe(17890);
    expect(daemonUrl(17890)).toBe('ws://127.0.0.1:17890');
  });

  it('parse port hanya 1-65535', () => {
    expect(parsePortInput('17890')).toBe(17890);
    expect(parsePortInput(' 8080 ')).toBe(8080);
    for (const bad of ['0', '65536', '-1', 'abc', '1.5', '', '12 34']) {
      expect(parsePortInput(bad), bad).toBeNull();
    }
    expect(isValidPort(1)).toBe(true);
    expect(isValidPort(65535)).toBe(true);
    expect(isValidPort(0)).toBe(false);
    expect(isValidPort(1.5)).toBe(false);
  });

  it('errorMessage merapikan error', () => {
    expect(errorMessage(new Error(' baris satu\nbaris dua '))).toBe('baris satu baris dua');
    expect(errorMessage('teks')).toBe('kesalahan tidak diketahui');
  });
});

describe('urlMatchesPattern', () => {
  it('cocok dengan host dan skema yang sama', () => {
    expect(urlMatchesPattern('https://claude.ai/chat/abc', 'https://claude.ai/*')).toBe(true);
    expect(urlMatchesPattern('https://claude.ai/', 'https://claude.ai/*')).toBe(true);
    expect(urlMatchesPattern('https://claude.ai.evil.test/', 'https://claude.ai/*')).toBe(false);
    expect(urlMatchesPattern('http://claude.ai/chat', 'https://claude.ai/*')).toBe(false);
    expect(urlMatchesPattern('https://example.com/', 'https://claude.ai/*')).toBe(false);
    expect(urlMatchesPattern('bukan url', 'https://claude.ai/*')).toBe(false);
    expect(urlMatchesPattern('https://claude.ai/chat', 'bukan pola')).toBe(false);
  });
});
