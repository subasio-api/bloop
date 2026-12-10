// Item 68: the apps' file layer (Rust, `filelayer/`) runs in each browser engine as WebAssembly,
// fetched only when first asked for. It opens frames the Rust side sealed (the shared vectors in
// filelayer/tests/fixtures/file_rust.txt) and seals a file of several chunks that opens again.
import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const rust = Object.fromEntries(
  readFileSync(resolve('filelayer/tests/fixtures/file_rust.txt'), 'utf8')
    .split(/\r?\n/)
    .filter((l) => l && !l.startsWith('#'))
    .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
);

test('the file layer loads on demand and opens what the Rust side sealed', async ({ page }) => {
  const wasm: string[] = [];
  page.on('request', (r) => {
    if (r.url().includes('bloop_file_layer_wasm')) wasm.push(r.url());
  });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  expect(wasm, 'nothing of the file layer loads with the first screen').toEqual([]);

  const result = await page.evaluate(
    async ({ key, whole }) => {
      const path = '/src/transfer/fileLayer.ts';
      const { loadFileLayer, CHUNK_LEN, Suite } = await import(/* @vite-ignore */ path);
      const layer = await loadFileLayer();
      const hex = (h: string) => Uint8Array.from(h.match(/../g)!, (b) => parseInt(b, 16));
      const none = new Uint8Array();
      // Rust's frames for file 0: one 700-byte chunk of the shared pattern, then the end.
      const opener = new layer.FileOpener(hex(key), 0n, none);
      const chunk: Uint8Array = opener.open(hex(whole[0]));
      const ended = opener.open(hex(whole[1])) === undefined;
      const pattern = chunk.every((b, i) => b === ((Math.imul(i, 131) + 17) & 255));
      // A file of 2.5 chunks sealed here with this browser's pick of cipher, opened again.
      const fresh = layer.randomFileKey();
      const data = Uint8Array.from({ length: CHUNK_LEN * 2.5 }, (_, i) => i % 253);
      const sealer = new layer.FileSealer(fresh, 4n, Suite.best, none);
      const frames = [];
      for (let at = 0; at < data.length; at += CHUNK_LEN)
        frames.push(sealer.sealChunk(data.subarray(at, at + CHUNK_LEN)));
      frames.push(sealer.finish());
      const back = new layer.FileOpener(fresh, 4n, none);
      const parts: Uint8Array[] = frames.map((f: Uint8Array) => back.open(f)).filter(Boolean);
      const same =
        parts.reduce((n, p) => n + p.length, 0) === data.length &&
        parts.every((p, k) => p.every((b, i) => b === data[k * CHUNK_LEN + i]));
      return {
        length: chunk.length,
        pattern,
        ended,
        suite: frames[0][1],
        same,
        again: (await loadFileLayer()) === layer,
      };
    },
    { key: rust.key, whole: rust['xchacha.whole'].split(',') },
  );
  expect(result).toEqual({
    length: 700,
    pattern: true,
    ended: true,
    suite: 2,
    same: true,
    again: true,
  });
  expect(wasm.filter((u) => u.endsWith('.wasm'))).toHaveLength(1);
});
