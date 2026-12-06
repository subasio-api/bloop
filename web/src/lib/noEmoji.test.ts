import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// The product has no emoji: icons come from lucide-react or original SVG.
const root = resolve(__dirname, '../../..');
const pictographic = /\p{Extended_Pictographic}|️|⃣/u;
const self = resolve(__filename);

function files(path: string): string[] {
  const s = statSync(path, { throwIfNoEntry: false });
  if (!s) return [];
  if (!s.isDirectory()) return [path];
  return readdirSync(path).flatMap((f) => (f === 'pkg' || f === 'node_modules' ? [] : files(join(path, f))));
}

describe('no emoji in the product', () => {
  it('finds none in web/src, index.html, the manifest and shared/src', () => {
    const targets = [
      ...files(join(root, 'web/src')),
      join(root, 'web/index.html'),
      ...files(join(root, 'web/public')).filter((f) => f.endsWith('.webmanifest')),
      ...files(join(root, 'shared/src')),
    ].filter((f) => resolve(f) !== self && /\.(tsx?|css|html|webmanifest|json|svg)$/.test(f));
    expect(targets.length).toBeGreaterThan(10);
    const hits = targets.flatMap((f) =>
      readFileSync(f, 'utf8')
        .split('\n')
        .map((l, i) => (pictographic.test(l) ? `${f}:${i + 1}` : ''))
        .filter(Boolean),
    );
    expect(hits).toEqual([]);
  });
});
