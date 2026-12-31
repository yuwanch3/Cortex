import { describe, expect, it } from 'vitest';

import { commandKey, inspectBlock, parseCommandBlocks } from '../src/parser';
import { MULTIPLE_COMMANDS_MESSAGE } from '../src/protocol';

describe('inspectBlock', () => {
  it('menerima satu objek JSON dengan command string', () => {
    expect(inspectBlock('  {"command":"read_context","id":"stack-react"}\n')).toEqual({
      kind: 'candidate',
      name: 'read_context',
      value: { command: 'read_context', id: 'stack-react' },
    });
  });

  it('mengabaikan teks bukan JSON, array, JSON rusak, dan objek tanpa command', () => {
    for (const block of [
      'console.log("halo")',
      '',
      '   ',
      '[{"command":"search_vault","query":"react"}]',
      '{"query":"react"}',
      '{"command":123}',
      '{"command":"search_vault","query":"react"} {"command":"read_context","id":"x"}',
      '{"command":"search_vault","query":"react"} trailing',
      'null',
      '"command"',
    ]) {
      expect(inspectBlock(block), block).toEqual({ kind: 'not-command' });
    }
  });
});

describe('parseCommandBlocks', () => {
  it('tanpa kandidat perintah → none', () => {
    expect(parseCommandBlocks([])).toEqual({ kind: 'none' });
    expect(parseCommandBlocks(['console.log(1)', '{"foo":"bar"}', 'bukan json'])).toEqual({
      kind: 'none',
    });
  });

  it('search_vault', () => {
    expect(parseCommandBlocks(['{"command":"search_vault","query":"react"}'])).toEqual({
      kind: 'command',
      command: { command: 'search_vault', params: { query: 'react' } },
    });
  });

  it('read_context', () => {
    expect(parseCommandBlocks(['{"command":"read_context","id":"stack-react"}'])).toEqual({
      kind: 'command',
      command: { command: 'read_context', params: { id: 'stack-react' } },
    });
  });

  it('save_memory dengan dan tanpa project', () => {
    expect(
      parseCommandBlocks([
        '{"command":"save_memory","title":"Gaya santai","content":"Gunakan bahasa santai."}',
      ]),
    ).toEqual({
      kind: 'command',
      command: {
        command: 'save_memory',
        params: { title: 'Gaya santai', content: 'Gunakan bahasa santai.' },
      },
    });

    expect(
      parseCommandBlocks([
        '{"command":"save_memory","title":"Keputusan","content":"Pakai SQLite.","project":"snapback"}',
      ]),
    ).toEqual({
      kind: 'command',
      command: {
        command: 'save_memory',
        params: { title: 'Keputusan', content: 'Pakai SQLite.', project: 'snapback' },
      },
    });
  });

  it('mengabaikan field tambahan dan memilih blok perintah di antara blok lain', () => {
    const result = parseCommandBlocks([
      'console.log("contoh")',
      '{"command":"read_context","id":"stack-react","extra":true}',
      '{"foo":"bar"}',
    ]);
    expect(result).toEqual({
      kind: 'command',
      command: { command: 'read_context', params: { id: 'stack-react' } },
    });
  });

  it('lebih dari satu perintah → error, tidak ada yang dijalankan', () => {
    expect(
      parseCommandBlocks([
        '{"command":"search_vault","query":"react"}',
        '{"command":"read_context","id":"stack-react"}',
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });

    expect(
      parseCommandBlocks([
        '{"command":"read_context","id":"a"}',
        '{"command":"read_context","id":"a"}',
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });

    // Kandidat rusak tetap dihitung sebagai perintah kedua.
    expect(
      parseCommandBlocks([
        '{"command":"read_context","id":"a"}',
        '{"command":"tidak_dikenal"}',
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });
  });

  it('perintah tidak dikenal → error', () => {
    const result = parseCommandBlocks(['{"command":"run_shell","cmd":"whoami"}']);
    expect(result).toEqual({ kind: 'error', message: 'Perintah tidak dikenal: run_shell.' });
  });

  it('parameter tidak valid → error satu baris', () => {
    const cases: Array<[string, string]> = [
      ['{"command":"search_vault"}', 'Perintah search_vault tidak valid: "query" harus berupa string.'],
      [
        '{"command":"search_vault","query":123}',
        'Perintah search_vault tidak valid: "query" harus berupa string.',
      ],
      ['{"command":"read_context"}', 'Perintah read_context tidak valid: "id" harus berupa string.'],
      [
        '{"command":"read_context","id":["a"]}',
        'Perintah read_context tidak valid: "id" harus berupa string.',
      ],
      [
        '{"command":"save_memory","content":"isi"}',
        'Perintah save_memory tidak valid: "title" harus berupa string.',
      ],
      [
        '{"command":"save_memory","title":"judul"}',
        'Perintah save_memory tidak valid: "content" harus berupa string.',
      ],
      [
        '{"command":"save_memory","title":"judul","content":"isi","project":5}',
        'Perintah save_memory tidak valid: "project" harus berupa string jika diisi.',
      ],
    ];
    for (const [block, message] of cases) {
      const result = parseCommandBlocks([block]);
      expect(result, block).toEqual({ kind: 'error', message });
      if (result.kind === 'error') {
        expect(result.message).not.toContain('\n');
      }
    }
  });

  it('commandKey stabil untuk deduplikasi', () => {
    const a = parseCommandBlocks(['{"command":"read_context","id":"stack-react"}']);
    const b = parseCommandBlocks(['{ "id": "stack-react", "command": "read_context" }']);
    expect(a.kind).toBe('command');
    expect(b.kind).toBe('command');
    if (a.kind === 'command' && b.kind === 'command') {
      expect(commandKey(a.command)).toBe(commandKey(b.command));
      expect(commandKey(a.command)).toBe('read_context:{"id":"stack-react"}');
    }
  });
});
