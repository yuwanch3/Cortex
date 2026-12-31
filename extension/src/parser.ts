import type { AssistantBlock } from './adapters/types';
import {
  COMMAND_FORMAT_MESSAGE,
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
  | { kind: 'ignore' }
  | { kind: 'malformed' }
  | { kind: 'candidate'; name: string; value: Record<string, unknown> };

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * Memeriksa satu blok kode.
 * - Objek JSON dengan field `command` string → kandidat perintah.
 * - Blok berlabel `cortex` yang bukan kandidat, JSON dengan field `command`
 *   bertipe lain, atau JSON yang memakai nama perintah sebagai key → malformed.
 * - Blok lain diabaikan tanpa menebak.
 */
export function inspectBlock(block: AssistantBlock): BlockCheck {
  const text = block.text.trim();
  const cortexLabel = block.label.trim().toLowerCase() === 'cortex';

  if (!text.startsWith('{')) {
    return cortexLabel ? { kind: 'malformed' } : { kind: 'ignore' };
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return cortexLabel ? { kind: 'malformed' } : { kind: 'ignore' };
  }
  if (!isPlainObject(parsed)) {
    return cortexLabel ? { kind: 'malformed' } : { kind: 'ignore' };
  }

  if (typeof parsed.command === 'string') {
    return { kind: 'candidate', name: parsed.command, value: parsed };
  }

  const keys = Object.keys(parsed);
  if (
    keys.includes('command') ||
    keys.some((key) => isCommandName(key)) ||
    cortexLabel
  ) {
    return { kind: 'malformed' };
  }
  return { kind: 'ignore' };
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
 * - Tidak ada kandidat dan tidak ada blok rusak → `none`.
 * - Lebih dari satu kandidat → error, tidak ada yang dijalankan.
 * - Ada blok berlabel cortex / memakai nama perintah sebagai key yang bukan
 *   kandidat → error format, tidak ada yang dijalankan.
 * - Satu kandidat valid → `command`; kandidat rusak → `error`.
 */
export function parseCommandBlocks(blocks: readonly AssistantBlock[]): ParseResult {
  const checks = blocks.map((block) => inspectBlock(block));
  const candidates = checks.filter(
    (check): check is Extract<BlockCheck, { kind: 'candidate' }> =>
      check.kind === 'candidate',
  );
  const hasMalformed = checks.some((check) => check.kind === 'malformed');

  if (candidates.length > 1) {
    return { kind: 'error', message: MULTIPLE_COMMANDS_MESSAGE };
  }
  if (hasMalformed) {
    return { kind: 'error', message: COMMAND_FORMAT_MESSAGE };
  }
  if (candidates.length === 1) {
    const candidate = candidates[0]!;
    return buildCommand(candidate.name, candidate.value);
  }
  return { kind: 'none' };
}

/** Kunci deduplikasi untuk satu perintah: isi kanonik dari nama dan parameter. */
export function commandKey(command: ParsedCommand): string {
  return `${command.command}:${JSON.stringify(command.params)}`;
}
