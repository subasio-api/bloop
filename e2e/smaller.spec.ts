// Item 23: a smaller copy of a photo. Its size is shown before sending, it arrives as a smaller JPEG at the
// chosen size, the original is untouched, and a copy that would not be smaller is not offered.
import { readFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { pngBytes } from './fixtures.ts';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(
    (n) => {
      localStorage.setItem('bloop-pref:askFirst', 'false');
      if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
    },
    name,
  );
  // So Save is a plain download the test can read, not Chromium's file picker.
  await ctx.addInitScript(() => Reflect.deleteProperty(window, 'showSaveFilePicker'));
  return ctx.newPage();
}

async function pair(browser: Browser): Promise<[Page, Page]> {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea');
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return [a, b];
}

async function receive(to: Page, name: string): Promise<Buffer> {
  const card = to.getByTestId('inbox-file').filter({ hasText: name });
  const download = to.waitForEvent('download');
  await card.getByTestId('save').click({ timeout: 60_000 });
  return readFileSync(await (await download).path());
}

const CRC = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type), data]);
  let c = 0xffffffff;
  for (const byte of body) c = CRC[(c ^ byte) & 255]! ^ (c >>> 8);
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE((c ^ 0xffffffff) >>> 0);
  return Buffer.concat([len, body, crc]);
}

/** A 1600x1200 PNG of noise: big as a PNG, and much smaller as a JPEG at 800 px. */
function noisyPng(w = 1600, h = 1200): Buffer {
  const raw = Buffer.alloc((w * 3 + 1) * h);
  let s = 12345;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w * 3; x++) {
      s = (Math.imul(s, 1103515245) + 12345) >>> 0;
      raw[y * (w * 3 + 1) + 1 + x] = s >>> 24;
    }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 1 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

test('a smaller copy shows its size first and arrives as a smaller JPEG at the chosen size', async ({ browser }) => {
  const [a, b] = await pair(browser);
  const original = noisyPng();
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByRole('tab', { name: 'Smaller copy' }).click();
  await a.getByTestId('smaller-input').setInputFiles({ name: 'big.png', mimeType: 'image/png', buffer: original });
  const report = a.getByTestId('smaller-report');
  await expect(report).toContainText('% smaller', { timeout: 30_000 });
  await expect(report).toContainText('original on this device is not changed');
  await a.getByRole('radio', { name: /Small \(up to 800/ }).click();
  await expect(report).toContainText('% smaller', { timeout: 30_000 });
  await a.getByRole('button', { name: 'Send smaller copy' }).click();

  const got = await receive(b, 'big (smaller).jpg');
  expect([...got.subarray(0, 2)]).toEqual([0xff, 0xd8]);
  expect(got.length).toBeLessThan(original.length / 4);
  const size = await b.evaluate(async (b64) => {
    const bmp = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
    return [bmp.width, bmp.height];
  }, got.toString('base64'));
  expect(size).toEqual([800, 600]);
});

test('a smaller copy that would not be smaller is not offered', async ({ browser }) => {
  const [a] = await pair(browser);
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByRole('tab', { name: 'Smaller copy' }).click();
  await a.getByTestId('smaller-input').setInputFiles({ name: 'tiny.png', mimeType: 'image/png', buffer: pngBytes() });
  await expect(a.getByTestId('smaller-report')).toContainText('Send the original instead', { timeout: 30_000 });
  await expect(a.getByRole('button', { name: 'Send smaller copy' })).toBeDisabled();
});
