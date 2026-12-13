// B4: privacy tools. A private copy arrives with no GPS or camera details, the original is not changed,
// a cleaned link arrives without tracking parts, and a cover is solid in the picture that arrives.
import { readFileSync } from 'node:fs';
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

const enc = (s: string) => [...Buffer.from(s, 'latin1')];
const u16 = (n: number) => [n >> 8, n & 255];
const seg = (m: number, body: number[]) => [0xff, m, ...u16(body.length + 2), ...body];

/** A tiny JPEG (from the shared 1x1 one) with an Exif block that names a camera and a GPS position. */
function jpegWithGps(): Buffer {
  const base = Buffer.from(
    '/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAA//EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q==',
    'base64',
  );
  const u32 = (n: number) => [...u16(n >> 16), ...u16(n & 0xffff)];
  // IFD0: Make (SecretCam), GPS pointer; GPS IFD: one entry.
  const ifd0 = [...u16(2), ...u16(0x010f), ...u16(2), ...u32(10), ...u32(8 + 2 + 24 + 4 + 18), ...u16(0x8825), ...u16(4), ...u32(1), ...u32(8 + 2 + 24 + 4), ...u32(0)];
  const gps = [...u16(1), ...u16(1), ...u16(2), ...u32(2), ...enc('N\0'), 0, 0, ...u32(0)];
  const tiff = [...enc('MM'), ...u16(42), ...u32(8), ...ifd0, ...gps, ...enc('SecretCam\0')];
  const exif = seg(0xe1, [...enc('Exif\0\0'), ...tiff]);
  return Buffer.concat([base.subarray(0, 2), Buffer.from(exif), base.subarray(2)]);
}

async function receive(to: Page, name: string): Promise<Buffer> {
  const card = to.getByTestId('inbox-file').filter({ hasText: name });
  const download = to.waitForEvent('download');
  await card.getByTestId('save').click({ timeout: 60_000 });
  return readFileSync(await (await download).path());
}

test('a private copy arrives without its GPS and camera details; the choice shows what was removed', async ({
  browser,
}) => {
  const [a, b] = await pair(browser);
  const original = jpegWithGps();
  expect(original.includes('SecretCam')).toBe(true);
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByRole('tab', { name: 'Private copy' }).click();
  await a.getByTestId('private-input').setInputFiles({ name: 'beach.jpg', mimeType: 'image/jpeg', buffer: original });
  const report = a.getByTestId('private-report');
  await expect(report).toContainText('Where it was taken (GPS)');
  await expect(report).toContainText('Camera make and model');
  await expect(report).toContainText('original on this device is not changed');
  await a.getByRole('button', { name: 'Send private copy' }).click();

  const got = await receive(b, 'beach (private).jpg');
  expect(got.includes('SecretCam')).toBe(false);
  expect(got.includes('Exif')).toBe(false);
  expect([...got.subarray(0, 2)]).toEqual([0xff, 0xd8]);
  // The picture data is the same bytes as the original's.
  expect(got.subarray(got.indexOf(Buffer.from([0xff, 0xdb])))).toEqual(
    original.subarray(original.indexOf(Buffer.from([0xff, 0xdb]))),
  );
});

test('a kind it cannot clean is said plainly and nothing is offered to send', async ({ browser }) => {
  const [a] = await pair(browser);
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByRole('tab', { name: 'Private copy' }).click();
  await a.getByTestId('private-input').setInputFiles({ name: 'x.heic', mimeType: 'image/heic', buffer: Buffer.from('....ftypheic....') });
  await expect(a.getByTestId('private-unsupported')).toBeVisible();
  await expect(a.getByRole('button', { name: 'Send private copy' })).toBeDisabled();
});

test('a cleaned link goes without tracking parts and a signed one is left alone', async ({ browser }) => {
  const [a, b] = await pair(browser);
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByLabel('Paste a link, or text with links').fill('look https://shop.example/p?id=4&utm_source=mail&fbclid=zz');
  await expect(a.getByTestId('link-report')).toContainText('shop.example');
  await expect(a.getByTestId('link-report')).toContainText('utm_source, fbclid');
  await expect(a.getByTestId('link-clean')).toHaveText('look https://shop.example/p?id=4');
  await a.getByRole('button', { name: 'Send cleaned text' }).click();
  await expect(b.getByText('look https://shop.example/p?id=4').first()).toBeVisible({ timeout: 30_000 });

  await a.getByLabel('Paste a link, or text with links').fill('https://files.example/f?X-Amz-Signature=ab&utm_source=x');
  await expect(a.getByTestId('link-report')).toContainText('signed link, left exactly as it is');
});

test('a cover is solid in the picture that arrives, and the rest is unchanged', async ({ browser }) => {
  const [a, b] = await pair(browser);
  await a.getByRole('button', { name: 'Privacy tools' }).click();
  await a.getByRole('tab', { name: 'Cover or crop' }).click();
  await a.getByTestId('cover-input').setInputFiles({ name: 'doc.png', mimeType: 'image/png', buffer: pngBytes() });
  const canvas = a.getByTestId('cover-canvas');
  await expect(canvas).toBeVisible();
  const box = (await canvas.boundingBox())!;
  // Drag over the left half of the picture.
  // Not on the very corner: the canvas has rounded corners, which a pointer misses.
  await a.mouse.move(box.x + 10, box.y + 10);
  await a.mouse.down();
  await a.mouse.move(box.x + box.width / 2, box.y + box.height - 1, { steps: 5 });
  await a.mouse.up();
  await a.getByRole('button', { name: 'Send edited picture' }).click();

  const got = await receive(b, 'doc (edited).png');
  expect(got.subarray(1, 4).toString()).toBe('PNG');
  const px = await b.evaluate(async (b64) => {
    const bmp = await createImageBitmap(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))]));
    const c = new OffscreenCanvas(bmp.width, bmp.height);
    const ctx = c.getContext('2d')!;
    ctx.drawImage(bmp, 0, 0);
    const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
    const at = (x: number, y: number) => [...d.subarray((y * bmp.width + x) * 4, (y * bmp.width + x) * 4 + 4)];
    return { w: bmp.width, left: at(5, 30), right: at(60, 30) };
  }, got.toString('base64'));
  expect(px.w).toBe(64);
  expect(px.left).toEqual([0, 0, 0, 255]);
  // The right edge is the original colour at that spot: (x*4+y*3) & 255 per channel byte.
  const orig = [(60 * 3 * 4 + 30 * 3) & 255, (((60 * 3 + 1) * 4) + 90) & 255, (((60 * 3 + 2) * 4) + 90) & 255, 255];
  expect(px.right).toEqual(orig);
});
