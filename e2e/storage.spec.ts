// P3: the file store for browsers without OPFS sync handles, against each engine's real database.
// (WebKit here behaves like a private Safari window: no OPFS, and no Blobs in the database.)
import { expect, test } from '@playwright/test';

test('a file kept in the browser database survives a reload and reads back whole', async ({
  page,
}) => {
  await page.goto('/');
  const write = (part: 'first' | 'rest') =>
    page.evaluate(async (part) => {
      const base = '/src/platform/stores/';
      const { chunkStore, PART_BYTES } = await import(/* @vite-ignore */ `${base}chunkStore.ts`);
      const { idbChunks } = await import(/* @vite-ignore */ `${base}chunkDbs.ts`);
      const store = chunkStore('idb', idbChunks());
      const total = PART_BYTES + 1000;
      const bytes = Uint8Array.from({ length: total }, (_, i) => i % 251);
      if (part === 'first') {
        await store.write('test', 0, bytes.subarray(0, PART_BYTES));
        return { at: await store.size('test'), same: true, left: 0 };
      }
      const at = await store.size('test');
      await store.write('test', at, bytes.subarray(at));
      const back = new Uint8Array(await (await store.file('test')).arrayBuffer());
      const same = back.length === total && back.every((b, i) => b === bytes[i]);
      await store.remove('test');
      return { at, same, left: (await store.names()).length };
    }, part);

  const first = await write('first');
  await page.reload();
  const rest = await write('rest');
  // Carried on from what the first visit saved, read back identical, and nothing left behind.
  expect(rest).toEqual({ at: first.at, same: true, left: 0 });
});
