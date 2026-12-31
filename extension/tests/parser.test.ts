import { describe, expect, it } from 'vitest';

import type { AssistantBlock } from '../src/adapters/types';
import { commandKey, inspectBlock, parseCommandBlocks } from '../src/parser';
import { COMMAND_FORMAT_MESSAGE, MULTIPLE_COMMANDS_MESSAGE } from '../src/protocol';

function block(text: string, label = ''): AssistantBlock {
  return { label, text };
}

describe('inspectBlock', () => {
  it('menerima satu objek JSON dengan command string', () => {
    expect(inspectBlock(block('  {"command":"read_context","id":"stack-react"}\n'))).toEqual({
      kind: 'candidate',
      name: 'read_context',
      value: { command: 'read_context', id: 'stack-react' },
    });
    expect(
      inspectBlock(block('{"command":"read_context","id":"stack-react"}', 'cortex')),
    ).toEqual({
      kind: 'candidate',
      name: 'read_context',
      value: { command: 'read_context', id: 'stack-react' },
    });
  });

  it('mengabaikan blok bukan perintah yang tidak berlabel cortex', () => {
    for (const value of [
      'console.log("halo")',
      '',
      '   ',
      '[{"command":"search_vault","query":"react"}]',
      '{"query":"react"}',
      '{"foo":"bar"}',
      '{"command":"search_vault","query":"react"} {"command":"read_context","id":"x"}',
      '{"command":"search_vault","query":"react"} trailing',
      'null',
      '"command"',
    ]) {
      expect(inspectBlock(block(value)), value).toEqual({ kind: 'ignore' });
    }
  });

  it('menandai JSON yang memakai nama perintah sebagai key atau command salah tipe', () => {
    for (const value of [
      '{"command":123}',
      '{"command":null}',
      '{"search_vault":{"query":"tes"}}',
      '{"read_context":{"id":"stack-react"}}',
      '{"save_memory":{"title":"A","content":"B"}}',
      '{"search_vault":"tes"}',
      '{"search_vault":{"query":"tes"},"lain":true}',
    ]) {
      expect(inspectBlock(block(value)), value).toEqual({ kind: 'malformed' });
    }
  });

  it('blok berlabel cortex yang bukan kandidat dianggap malformed', () => {
    for (const value of [
      'bukan json',
      '',
      '[{"command":"search_vault","query":"react"}]',
      '{"query":"react"}',
      '{"foo":"bar"}',
      '{"command":"search_vault","query":"react"} trailing',
    ]) {
      expect(inspectBlock(block(value, 'cortex')), value).toEqual({ kind: 'malformed' });
      expect(inspectBlock(block(value, ' Cortex ')), value).toEqual({ kind: 'malformed' });
    }
  });
});

describe('parseCommandBlocks', () => {
  it('tanpa kandidat perintah → none', () => {
    expect(parseCommandBlocks([])).toEqual({ kind: 'none' });
    expect(
      parseCommandBlocks([block('console.log(1)'), block('{"foo":"bar"}'), block('bukan json')]),
    ).toEqual({ kind: 'none' });
  });

  it('search_vault', () => {
    expect(parseCommandBlocks([block('{"command":"search_vault","query":"react"}')])).toEqual({
      kind: 'command',
      command: { command: 'search_vault', params: { query: 'react' } },
    });
  });

  it('read_context', () => {
    expect(parseCommandBlocks([block('{"command":"read_context","id":"stack-react"}')])).toEqual({
      kind: 'command',
      command: { command: 'read_context', params: { id: 'stack-react' } },
    });
  });

  it('save_memory dengan dan tanpa project', () => {
    expect(
      parseCommandBlocks([
        block('{"command":"save_memory","title":"Gaya santai","content":"Gunakan bahasa santai."}'),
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
        block(
          '{"command":"save_memory","title":"Keputusan","content":"Pakai SQLite.","project":"snapback"}',
        ),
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
      block('console.log("contoh")'),
      block('{"command":"read_context","id":"stack-react","extra":true}'),
      block('{"foo":"bar"}'),
    ]);
    expect(result).toEqual({
      kind: 'command',
      command: { command: 'read_context', params: { id: 'stack-react' } },
    });
  });

  it('blok berlabel cortex dengan perintah valid tetap dijalankan', () => {
    expect(
      parseCommandBlocks([block('{"command":"search_vault","query":"react"}', 'cortex')]),
    ).toEqual({
      kind: 'command',
      command: { command: 'search_vault', params: { query: 'react' } },
    });
  });

  it('lebih dari satu perintah → error, tidak ada yang dijalankan', () => {
    expect(
      parseCommandBlocks([
        block('{"command":"search_vault","query":"react"}'),
        block('{"command":"read_context","id":"stack-react"}'),
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });

    expect(
      parseCommandBlocks([
        block('{"command":"read_context","id":"a"}'),
        block('{"command":"read_context","id":"a"}'),
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });

    // Kandidat rusak tetap dihitung sebagai perintah kedua.
    expect(
      parseCommandBlocks([
        block('{"command":"read_context","id":"a"}'),
        block('{"command":"tidak_dikenal"}'),
      ]),
    ).toEqual({ kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE });
  });

  it('JSON dengan nama perintah sebagai key → error format, tidak dieksekusi', () => {
    const result = parseCommandBlocks([block('{"search_vault":{"query":"tes"}}')]);
    expect(result).toEqual({ kind: 'error', message: COMMAND_FORMAT_MESSAGE });
    if (result.kind === 'error') {
      expect(result.message).not.toContain('\n');
      expect(result.message).toContain('{"command":"search_vault","query":"..."}');
      expect(result.message).toContain('{"command":"read_context","id":"..."}');
      expect(result.message).toContain('{"command":"save_memory","title":"...","content":"...","project":"..."}');
    }

    expect(parseCommandBlocks([block('{"read_context":{"id":"stack-react"}}')])).toEqual({
      kind: 'error',
      message: COMMAND_FORMAT_MESSAGE,
    });
    expect(parseCommandBlocks([block('{"save_memory":{"title":"A","content":"B"}}', 'json')])).toEqual({
      kind: 'error',
      message: COMMAND_FORMAT_MESSAGE,
    });
  });

  it('blok berlabel cortex yang rusak → error format, tidak dieksekusi', () => {
    for (const value of [
      'bukan json',
      '',
      '{"query":"react"}',
      '[{"command":"search_vault","query":"react"}]',
      '{"command":"search_vault","query":"react"} trailing',
    ]) {
      expect(parseCommandBlocks([block(value, 'cortex')]), value).toEqual({
        kind: 'error',
        message: COMMAND_FORMAT_MESSAGE,
      });
    }
  });

  it('kandidat valid bercampur blok rusak → error format, tidak ada yang dijalankan', () => {
    expect(
      parseCommandBlocks([
        block('{"command":"search_vault","query":"react"}'),
        block('{"search_vault":{"query":"react"}}'),
      ]),
    ).toEqual({ kind: 'error', message: COMMAND_FORMAT_MESSAGE });
  });

  it('perintah tidak dikenal → error', () => {
    const result = parseCommandBlocks([block('{"command":"run_shell","cmd":"whoami"}')]);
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
    for (const [value, message] of cases) {
      const result = parseCommandBlocks([block(value)]);
      expect(result, value).toEqual({ kind: 'error', message });
      if (result.kind === 'error') {
        expect(result.message).not.toContain('\n');
      }
    }
  });

  it('commandKey stabil untuk deduplikasi', () => {
    const a = parseCommandBlocks([block('{"command":"read_context","id":"stack-react"}')]);
    const b = parseCommandBlocks([block('{ "id": "stack-react", "command": "read_context" }')]);
    expect(a.kind).toBe('command');
    expect(b.kind).toBe('command');
    if (a.kind === 'command' && b.kind === 'command') {
      expect(commandKey(a.command)).toBe(commandKey(b.command));
      expect(commandKey(a.command)).toBe('read_context:{"id":"stack-react"}');
    }
  });
});
