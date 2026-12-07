import { expect, test, type Browser } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

/** A device with WebRTC switched off for bloop (the relay switch), recording every websocket frame. */
async function device(browser: Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  await ctx.addInitScript(() => {
    (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay = true;
  });
  const page = await ctx.newPage();
  const binary: Buffer[] = [];
  const text: string[] = [];
  page.on('websocket', (ws) => {
    const keep = (f: { payload: string | Buffer }) =>
      typeof f.payload === 'string' ? text.push(f.payload) : binary.push(f.payload);
    ws.on('framesent', keep);
    ws.on('framereceived', keep);
  });
  return { page, binary, text };
}

test('"Direct only" refuses the relay and says so', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.page.addInitScript(() => localStorage.setItem('bloop-pref:directOnly', 'true'));
  await a.page.goto('/');
  await a.page.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.page.getByText('Waiting for someone to join')).toBeVisible();
  await b.page.goto(a.page.url());
  await expect(a.page.getByTestId('warning')).toContainText('Direct only');
  await a.page.waitForTimeout(1500);
  await expect(a.page.getByText('Encrypted relay')).toHaveCount(0);
  await expect(a.page.getByTestId('save')).toHaveCount(0);
});

test('turning "Direct only" on in Settings drops a relayed connection on both sides', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.page.goto('/');
  await a.page.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.page.getByText('Waiting for someone to join')).toBeVisible();
  await b.page.goto(a.page.url());
  await expect(a.page.getByText('Encrypted relay').first()).toBeVisible();
  await expect(b.page.getByTestId('person-card')).toHaveCount(1);

  await a.page.getByTestId('settings').click();
  await a.page.getByRole('checkbox', { name: 'Direct only' }).check();
  await a.page.keyboard.press('Escape');
  await expect(a.page.getByTestId('warning')).toContainText('Direct only');
  await expect(b.page.getByTestId('warning')).toContainText('only accepts direct connections');
  await expect(a.page.getByTestId('person-card')).toHaveCount(0);
  await expect(b.page.getByTestId('person-card')).toHaveCount(0);
});

test('a file crosses the encrypted relay with WebRTC off, and the server only sees ciphertext', async ({
  browser,
}, info) => {
  test.setTimeout(120_000);
  const a = await device(browser);
  const b = await device(browser);
  await a.page.goto('/');
  await a.page.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.page.getByText('Waiting for someone to join')).toBeVisible();
  await b.page.goto(a.page.url());
  await expect(a.page.getByTestId('person-card')).toHaveCount(1);
  await expect(b.page.getByTestId('person-card')).toHaveCount(1);
  await expect(a.page.getByText('Encrypted relay').first()).toBeVisible();

  // A recognisable plaintext: if any frame leaked it, the marker would show up in the capture.
  const marker = Buffer.from('BLOOP-PLAINTEXT-MARKER-0123456789');
  const body = Buffer.concat([...Array(40_000)].map(() => marker));
  mkdirSync(info.outputDir, { recursive: true });
  const path = join(info.outputDir, 'marker.bin');
  writeFileSync(path, Buffer.concat([body, randomBytes(1024)]));
  await a.page.getByTestId('file-input').setInputFiles(path);
  await expect(b.page.getByTestId('save')).toBeVisible({ timeout: 90_000 });

  // Everything binary on the wire is relay frames: none may contain the marker or the file name.
  expect(a.binary.length).toBeGreaterThan(5);
  const wire = Buffer.concat([...a.binary, ...b.binary]);
  expect(wire.includes(marker)).toBe(false);
  expect(wire.includes(Buffer.from('marker.bin'))).toBe(false);
  expect(a.text.concat(b.text).join('\n')).not.toContain('marker.bin');
  // Frames stay within the 256 KB limit.
  for (const f of [...a.binary, ...b.binary]) expect(f.length).toBeLessThanOrEqual(256 * 1024);
});
