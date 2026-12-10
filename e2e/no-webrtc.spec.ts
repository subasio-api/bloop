// Two devices that can't use WebRTC at all (as Playwright's WebKit can't) still trade files, whole,
import { NO_WORKER } from './fixtures.ts';
// over the encrypted relay. This is the path through the encryption and storage workers.
import { createHash, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  const page = await ctx.newPage();
  await page.addInitScript(() => {
    Reflect.deleteProperty(window, 'RTCPeerConnection');
    // So Save is a plain download the test can read, not Chromium's folder picker.
    Reflect.deleteProperty(window, 'showSaveFilePicker');
  });
  return page;
}

const sha256 = (b: Buffer) => createHash('sha256').update(b).digest('hex');

async function send(from: Page, to: Page, name: string, bytes: Buffer) {
  await from.getByTestId('file-input').setInputFiles({
    name,
    mimeType: 'application/octet-stream',
    buffer: bytes,
  });
  const card = to.getByTestId('inbox-file').filter({ hasText: name });
  const download = to.waitForEvent('download');
  // "Save" only appears once the file's hash matched.
  await card.getByTestId('save').click({ timeout: 60_000 });
  expect(sha256(readFileSync(await (await download).path()))).toBe(sha256(bytes));
}

// Without WebRTC only the encrypted relay carries a session: the Worker until item 70.
test.skip(NO_WORKER, 'relay frames need the Worker (item 70)');

test('files arrive whole in both directions over the relay', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  for (const p of [a, b]) await expect(p.getByTestId('via')).toHaveText('Relay');

  // Several relay chunks plus a part of one, and an empty file.
  await send(a, b, 'there.bin', randomBytes(3 * 1024 * 1024 + 123));
  await send(b, a, 'back.bin', randomBytes(600 * 1024));
  await send(a, b, 'empty.bin', Buffer.alloc(0));
});
