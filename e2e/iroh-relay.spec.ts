// Item 70: with no WebRTC, two pages meet over Nostr and
// carry their session through an iroh relay (the local one from `net/examples/test_relay.rs`, as
// built apps use n0's). Files arrive whole, and the relay's socket carries only ciphertext.
import { createHash, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, test, type Browser, type Page } from '@playwright/test';

const IROH = `127.0.0.1:${process.env.E2E_IROH_PORT ?? '7449'}`;
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

/** Everything each page sent to the iroh relay. */
const sent = new Map<Page, Buffer[]>();

async function device(browser: Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  const page = await ctx.newPage();
  await page.addInitScript(() => {
    Reflect.deleteProperty(window, 'RTCPeerConnection');
    Reflect.deleteProperty(window, 'showSaveFilePicker');
  });
  const frames: Buffer[] = [];
  sent.set(page, frames);
  page.on('websocket', (ws) => {
    if (!ws.url().includes(IROH)) return;
    ws.on('framesent', (f) => frames.push(Buffer.from(f.payload)));
  });
  return page;
}

const bytesSent = (p: Page) => sent.get(p)!.reduce((n, f) => n + f.length, 0);

const sha256 =(b: Buffer) => createHash('sha256').update(b).digest('hex');

async function send(from: Page, to: Page, name: string, bytes: Buffer) {
  await from.getByTestId('file-input').setInputFiles({ name, mimeType: 'application/octet-stream', buffer: bytes });
  const card = to.getByTestId('inbox-file').filter({ hasText: name });
  const download = to.waitForEvent('download');
  // "Save" only appears once the file's hash matched.
  await card.getByTestId('save').click({ timeout: 90_000 });
  expect(sha256(readFileSync(await (await download).path()))).toBe(sha256(bytes));
}

test('without WebRTC, files cross an iroh relay whole and sealed', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  for (const p of [a, b]) await expect(p.getByTestId('via')).toHaveText('Relay', { timeout: 30_000 });

  // Several relay frames (each several datagrams) and a part of one; a readable one; an empty one.
  await send(a, b, 'there.bin', randomBytes(3 * 1024 * 1024 + 123));
  const plain = Buffer.from('meet me by the fountain at noon\n'.repeat(4000));
  const before = bytesSent(b);
  await send(b, a, 'note.txt', plain);
  // Text goes packed over the relay: far fewer bytes than the file (128 KB) crossed it.
  expect(bytesSent(b) - before).toBeLessThan(plain.length / 4);
  await send(a, b, 'empty.bin', Buffer.alloc(0));

  // Both pages used the relay, and nothing readable went through it.
  for (const p of [a, b]) expect(sent.get(p)!.length).toBeGreaterThan(10);
  const all = Buffer.concat([...sent.get(a)!, ...sent.get(b)!]);
  for (const word of ['fountain', 'note.txt', 'there.bin', 'Create Room'])
    expect(all.includes(Buffer.from(word)), word).toBe(false);
});
