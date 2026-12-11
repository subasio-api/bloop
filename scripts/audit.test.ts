import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
// @ts-expect-error plain .mjs script, no types
import { ignoredIds } from './audit.mjs';

describe('audit exceptions', () => {
  it('reads only the quoted ids, never ids inside comments', () => {
    const toml = '[advisories]\nignore = [\n  # "RUSTSEC-0000-0001" not this one\n  "RUSTSEC-2026-0620", # why\n  "RUSTSEC-2023-0071",\n]\n';
    expect(ignoredIds(toml)).toEqual(['RUSTSEC-2026-0620', 'RUSTSEC-2023-0071']);
  });

  it('ignores nothing without a list', () => {
    expect(ignoredIds('[advisories]\n')).toEqual([]);
  });

  it('net/audit.toml gives a reason above every exception', () => {
    const lines = readFileSync(join(process.cwd(), 'net', 'audit.toml'), 'utf8').split('\n');
    const ids = ignoredIds(lines.join('\n'));
    expect(ids.length).toBeGreaterThan(0);
    for (const id of ids) {
      const at = lines.findIndex((line) => line.trim().startsWith(`"${id}"`));
      const above = lines.slice(0, at).reverse().find((line) => line.trim() !== '');
      // Directly under a comment, or under another id that shares the comment above it.
      expect(above?.trim().startsWith('#') || /^"RUSTSEC-/.test(above?.trim() ?? ''), id).toBe(true);
    }
  });
});
