// Item 9: with nothing local but the web app, two browsers meet and send a file. The app is built as
// it ships (the public Nostr and iroh relays in `web/src/lib/publicSignal.ts`, which its policy names)
// and served as static files; every socket the pages open must go to one of those public hosts.
// It needs the internet, so it runs only when asked:
//   BLOOP_PUBLIC=1 npx playwright test --project=chromium public
import { expect, test, type Browser, type Page } from '@playwright/test';
import { createHash, randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { build, preview, type PreviewServer } from 'vite';
import { PUBLIC_IROH_RELAYS, PUBLIC_NOSTR_RELAYS } from '../web/src/lib/publicSignal.ts';

test.skip(process.env.BLOOP_PUBLIC !== '1', 'needs the internet: BLOOP_PUBLIC=1');
test.describe.configure({ mode: 'serial', timeout: 180_000 });

const PUBLIC_HOSTS = [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_IROH_RELAYS].map((u) => new URL(u).host);
let server: PreviewServer;
let out: string;
let url: string;
const open: { close(): Promise<void> }[] = [];
const sockets: string[] = [];

test.beforeAll(async () => {
  const root = resolve('web');
  out = mkdtempSync(join(tmpdir(), 'bloop-e2e-public-'));
  // The lists a release build uses: whatever another spec in this worker set for local relays goes.
  delete process.env.VITE_NOSTR_RELAYS;
  delete process.env.VITE_IROH_RELAYS;
  const configFile = join(root, 'vite.config.ts');
  await build({ root, configFile, logLevel: 'error', build: { outDir: out, emptyOutDir: true } });
  server = await preview({ root, configFile, logLevel: 'error', build: { outDir: out }, preview: { port: 4374 } });
  url = server.resolvedUrls!.local[0];
});
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.afterAll(async () => {
  await server?.close();
  if (out) rmSync(out, { recursive: true, force: true });
});

async function device(browser: Browser, noWebRtc: boolean): Promise<Page> {
  const ctx = await browser.newContext({ baseURL: url, storageState: { cookies: [], origins: [] } });
  open.push(ctx);
  await ctx.addInitScript((off) => {
    delete (window as { showSaveFilePicker?: unknown }).showSaveFilePicker;
    if (off) Reflect.deleteProperty(window, 'RTCPeerConnection');
  }, noWebRtc);
  const page = await ctx.newPage();
  page.on('websocket', (ws) => sockets.push(ws.url()));
  await page.goto('/');
  await page.getByTestId('onboarding').getByRole('button', { name: 'Skip' }).click();
  return page;
}

async function meetAndSend(browser: Browser, noWebRtc: boolean) {
  sockets.length = 0;
  const a = await device(browser, noWebRtc);
  await a.getByRole('button', { name: 'Create Room' }).click();
  const b = await device(browser, noWebRtc);
  await b.goto(a.url());
  await a.getByTestId('join-request').getByRole('button', { name: 'Allow' }).click({ timeout: 60_000 });
  await expect(a.getByTestId('person-card')).toHaveCount(1, { timeout: 60_000 });
  await expect(b.getByTestId('person-card')).toHaveCount(1, { timeout: 60_000 });

  const dir = mkdtempSync(join(tmpdir(), 'bloop-e2e-public-file-'));
  try {
    const bytes = randomBytes(256 * 1024);
    const file = join(dir, 'public.bin');
    writeFileSync(file, bytes);
    await a.getByTestId('file-input').setInputFiles(file);
    await b.getByTestId('accept-file').click({ timeout: 60_000 });
    const download = b.waitForEvent('download', { timeout: 90_000 });
    await b.getByTestId('save').click({ timeout: 90_000 });
    const got = readFileSync((await (await download).path())!);
    const hash = (x: Buffer) => createHash('sha256').update(x).digest('hex');
    expect(hash(got)).toBe(hash(bytes));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }

  // Only the public hosts the build names, besides the page's own origin; nothing on this computer.
  const elsewhere = sockets.filter((s) => !PUBLIC_HOSTS.includes(new URL(s).host));
  expect(elsewhere).toEqual([]);
  expect(sockets.some((s) => PUBLIC_NOSTR_RELAYS.some((r) => s.startsWith(r)))).toBe(true);
}

test('two browsers meet over public Nostr relays and send a file', async ({ browser }) => {
  await meetAndSend(browser, false);
});

test('without WebRTC, the file crosses a public iroh relay', async ({ browser }) => {
  await meetAndSend(browser, true);
  expect(sockets.some((s) => PUBLIC_IROH_RELAYS.some((r) => s.startsWith(r)))).toBe(true);
});
