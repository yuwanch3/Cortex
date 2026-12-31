import {
  isCommandName,
  MULTIPLE_COMMANDS_MESSAGE,
  singleLine,
  type CommandParams,
  type ParsedCommand,
} from './protocol';

export type ParseResult =
  | { kind: 'none' }
  | { kind: 'command'; command: ParsedCommand }
  | { kind: 'error'; message: string };

type BlockCheck =
  | { kind: 'not-command' }
  | { kind: 'candidate'; name: string; value: Record<string, unknown> };

/**
 * Memeriksa satu blok kode. Blok hanya dianggap kandidat perintah jika isinya
 * tepat satu objek JSON dengan field `command` berupa string. Blok lain
 * (bukan JSON, array, atau JSON tanpa `command`) diabaikan tanpa menebak.
 */
export function inspectBlock(block: string): BlockCheck {
  const trimmed = block.trim();
  if (!trimmed.startsWith('{')) return { kind: 'not-command' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return { kind: 'not-command' };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { kind: 'not-command' };
  }
  const value = parsed as Record<string, unknown>;
  if (typeof value.command !== 'string') return { kind: 'not-command' };
  return { kind: 'candidate', name: value.command, value };
}

function invalid(command: string, detail: string): ParseResult {
  return { kind: 'error', message: `Perintah ${command} tidak valid: ${detail}` };
}

function buildCommand(name: string, value: Record<string, unknown>): ParseResult {
  if (!isCommandName(name)) {
    return { kind: 'error', message: `Perintah tidak dikenal: ${singleLine(name)}.` };
  }

  switch (name) {
    case 'search_vault': {
      if (typeof value.query !== 'string') {
        return invalid(name, '"query" harus berupa string.');
      }
      return { kind: 'command', command: { command: name, params: { query: value.query } } };
    }
    case 'read_context': {
      if (typeof value.id !== 'string') {
        return invalid(name, '"id" harus berupa string.');
      }
      return { kind: 'command', command: { command: name, params: { id: value.id } } };
    }
    case 'save_memory': {
      if (typeof value.title !== 'string') {
        return invalid(name, '"title" harus berupa string.');
      }
      if (typeof value.content !== 'string') {
        return invalid(name, '"content" harus berupa string.');
      }
      if (value.project !== undefined && typeof value.project !== 'string') {
        return invalid(name, '"project" harus berupa string jika diisi.');
      }
      const params: CommandParams = {
        title: value.title,
        content: value.content,
        ...(typeof value.project === 'string' ? { project: value.project } : {}),
      };
      return { kind: 'command', command: { command: name, params } };
    }
  }
}

/**
 * Mengurai semua blok kode pada balasan AI terakhir.
 * - Tidak ada kandidat perintah → `none`.
 * - Lebih dari satu kandidat → error, tidak ada yang dijalankan.
 * - Satu kandidat valid → `command`; kandidat rusak → `error`.
 */
export function parseCommandBlocks(blocks: readonly string[]): ParseResult {
  const candidates = blocks
    .map((block) => inspectBlock(block))
    .filter((check): check is Extract<BlockCheck, { kind: 'candidate' }> => check.kind === 'candidate');

  if (candidates.length === 0) return { kind: 'none' };
  if (candidates.length > 1) {
    return { kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE };
  }

  const candidate = candidates[0]!;
  return buildCommand(candidate.name, candidate.value);
}

/** Kunci deduplikasi untuk satu perintah: isi kanonik dari nama dan parameter. */
export function commandKey(command: ParsedCommand): string {
  return `${command.command}:${JSON.stringify(command.params)}`;
}
