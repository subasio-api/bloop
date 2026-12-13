import { expect, test, type Browser, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function bigFile(name: string, mb: number) {
  const path = join(test.info().outputDir, name);
  mkdirSync(test.info().outputDir, { recursive: true });
  writeFileSync(path, randomBytes(mb * 1024 * 1024));
  return path;
}

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  const page = await ctx.newPage();
  const frames: string[] = [];
  const logs: string[] = [];
  page.on('websocket', (ws) => {
    ws.on('framesent', (f) => frames.push(String(f.payload)));
    ws.on('framereceived', (f) => frames.push(String(f.payload)));
  });
  page.on('console', (m) => logs.push(m.text()));
  return { page, frames, logs };
}

async function createRoom(page: Page) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Create Room' }).click();
  await expect(page.getByText('Waiting for someone to join')).toBeVisible();
  return page.url();
}

const cards = (p: Page) => p.getByTestId('person-card');

test('theme follows the system, toggles and persists across reload', async ({ browser }) => {
  const ctx = await browser.newContext({ colorScheme: 'dark' });
  open.push(ctx);
  const p = await ctx.newPage();
  await p.goto('/');
  await expect(p.locator('html')).toHaveAttribute('data-theme', 'dark');
  await p.getByTestId('theme-toggle').click();
  await expect(p.locator('html')).toHaveAttribute('data-theme', 'light');
  await p.reload();
  await expect(p.locator('html')).toHaveAttribute('data-theme', 'light');
  await p.getByTestId('theme-toggle').click();
  await p.reload();
  await expect(p.locator('html')).toHaveAttribute('data-theme', 'dark');
});

// Playwright's WebKit build on Windows ships without WebRTC (RTCPeerConnection is undefined), so
// the tests that expect a direct link are skipped there. Real Safari has WebRTC; engines without it
// stay on the relay, which the test below covers.
const NO_RTC_ENGINE = 'webkit';
const noRtc = (name: string) => name === NO_RTC_ENGINE;
test.beforeEach(({ browserName }, info) => {
  const standalone = /^(theme follows|an engine without WebRTC)/.test(info.title);
  test.skip(noRtc(browserName) && !standalone, 'Playwright WebKit on Windows has no WebRTC');
});

test('an engine without WebRTC still connects, over the relay', async ({
  browser,
  browserName,
}) => {
  test.skip(!noRtc(browserName), 'only meaningful where WebRTC is missing');
  const a = await device(browser);
  const b = await device(browser);
  await b.page.goto(await createRoom(a.page));
  await expect(cards(a.page)).toHaveCount(1);
  await expect(cards(b.page)).toHaveCount(1);
  await expect(a.page.getByTestId('via')).toHaveText(/^(Relay|Slow route)$/);
  await a.page.getByLabel('Message or text to send').fill('over the relay');
  await a.page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(b.page.getByTestId('inbox-text')).toContainText('over the relay');
});

test('two devices connect with matching safety codes', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const link = await createRoom(a.page);
  expect(new URL(link).pathname).toMatch(/^\/r\/\d+$/);
  await b.page.goto(link);
  await expect(cards(a.page)).toHaveCount(1);
  await expect(cards(b.page)).toHaveCount(1);
  // The four fruits sit behind the lock on the person's orb.
  const fruits = async (p: typeof a.page) => {
    await p.getByRole('button', { name: /^Security with/ }).click();
    return p.getByTestId('safety-code').locator('li').allInnerTexts();
  };
  const ea = await fruits(a.page);
  expect(ea).toHaveLength(4);
  for (const label of ea) expect(label).toMatch(/^(Red|Orange|Yellow|Green|Teal|Blue|Purple|Pink) \w+$/);
  await expect(a.page.getByTestId('safety-code').locator('li svg')).toHaveCount(4);
  expect(ea).toEqual(await fruits(b.page));
  await expect(a.page.getByTestId('via')).toHaveText(/^(Nearby|Direct)$/);
  await a.page.getByTestId('via').click();
  await expect(a.page.getByTestId('via-panel')).toContainText('end-to-end encrypted');
  // The server never saw the password.
  const password = new URL(link).hash.slice(1);
  expect(a.frames.concat(b.frames).some((f) => f.includes(password))).toBe(false);
});

test('a wrong code is refused and never connects', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const link = new URL(await createRoom(a.page));
  const [w1, w2] = link.hash.slice(1).split('.')[0].split('-');
  const wrong = w1 === 'tiger' ? 'zebra' : 'tiger';
  await b.page.goto('/join');
  await b.page.getByLabel('Room code').fill(`${wrong}-${link.pathname.split('/')[2]}-${w2}`);
  await b.page.getByRole('button', { name: 'Join', exact: true }).click();
  // The joiner asks for the room's secret in a lobby made from the whole spoken code: a wrong code
  // finds nobody to ask, so no room at all.
  await expect(b.page.getByRole('alert')).toContainText('no room');
  await expect(cards(a.page)).toHaveCount(0);
});

test('the host sees a countdown while spoken joins are paused, and it goes when time is up', async ({ browser }) => {
  const a = await device(browser);
  await createRoom(a.page);
  await expect(a.page.getByTestId('spoken-pause')).toHaveCount(0);
  // What the room does after the third word change in ten minutes (the rule itself is unit tested
  // in `hostRoom.test.ts`): hand the app the new words and when the pause ends.
  const pause = (ms: number) =>
    a.page.evaluate(async (ms) => {
      const { takeNewWords } = await import('/src/room/newWords.ts');
      const mesh = (window as unknown as { __bloop: { code: never } }).__bloop;
      takeNewWords(mesh.code, 'moss-pearl', Date.now() + ms);
    }, ms);
  await pause(120_000);
  await expect(a.page.getByTestId('spoken-pause')).toContainText(/opens again in [12]:\d\d/);
  const first = await a.page.getByTestId('spoken-pause').innerText();
  await expect.poll(() => a.page.getByTestId('spoken-pause').innerText()).not.toBe(first);
  await pause(2500);
  await expect(a.page.getByTestId('spoken-pause')).toContainText('0:0');
  await expect(a.page.getByTestId('spoken-pause')).toHaveCount(0, { timeout: 6000 });
});

test('text, chat and typing go peer to peer, never through the server', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await b.page.goto(await createRoom(a.page));
  await expect(cards(a.page)).toHaveCount(1);

  await a.page.getByLabel('Message or text to send').fill('secret clipboard text 123');
  await a.page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(b.page.getByTestId('inbox-text')).toContainText('secret clipboard text 123');

  await b.page.getByLabel('Chat message', { exact: true }).pressSequentially('hello from b');
  await expect(a.page.getByText('is typing…')).toBeVisible();
  await b.page.getByLabel('Chat message', { exact: true }).press('Enter');
  await expect(a.page.getByTestId('chat-list')).toContainText('hello from b');

  const all = a.frames.concat(b.frames).join('\n');
  expect(all).not.toContain('secret clipboard');
  expect(all).not.toContain('hello from b');
});

test('a 50 MB file reaches two devices intact', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const c = await device(browser);
  const link = await createRoom(a.page);
  await b.page.goto(link);
  await c.page.goto(link);
  await expect(cards(a.page)).toHaveCount(2);
  await a.page.getByTestId('file-input').setInputFiles(bigFile('big.bin', 50));
  // "Save" only appears after the BLAKE3 hash matched.
  await expect(b.page.getByTestId('save')).toBeVisible({ timeout: 90_000 });
  await expect(c.page.getByTestId('save')).toBeVisible({ timeout: 90_000 });
  const size = await b.page.evaluate(async () => {
    const dir = await navigator.storage.getDirectory();
    for await (const [, h] of (
      dir as unknown as { entries(): AsyncIterable<[string, FileSystemFileHandle]> }
    ).entries())
      return (await h.getFile()).size;
  });
  expect(size).toBe(50 * 1024 * 1024);
});

test('an interrupted transfer resumes where it stopped', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await b.page.goto(await createRoom(a.page));
  await expect(cards(a.page)).toHaveCount(1);
  await a.page.getByTestId('file-input').setInputFiles(bigFile('resume.bin', 60));
  await expect
    .poll(
      async () =>
        Number(
          await b.page
            .getByRole('progressbar')
            .getAttribute('aria-valuenow')
            .catch(() => 0),
        ),
      { timeout: 60_000 },
    )
    .toBeGreaterThan(10);
  await a.page.evaluate(() => (window as unknown as { __bloop: { drop(): void } }).__bloop.drop());
  await expect(b.page.getByTestId('save')).toBeVisible({ timeout: 90_000 });
  expect(b.logs.some((l) => l.startsWith('bloop: resuming resume.bin at'))).toBe(true);
});

test('a merge is remembered after reload and rejoin', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const c = await device(browser);
  const link = await createRoom(a.page);
  await b.page.goto(link);
  await c.page.goto(link);
  await expect(cards(a.page)).toHaveCount(2);

  await cards(a.page).first().getByRole('button', { name: /^More for/ }).click();
  await a.page.getByRole('menuitem', { name: /^Merge with/ }).first().click();
  await expect(cards(a.page)).toHaveCount(1);
  await cards(a.page).first().getByRole('button', { name: /^More for/ }).click();
  await a.page.getByRole('menuitem', { name: 'Rename' }).click();
  await a.page.getByLabel('New name').fill('Maya');
  await a.page.getByLabel('New name').press('Enter');
  await expect(cards(a.page).first()).toHaveAttribute('data-name', 'Maya');

  await a.page.reload();
  await expect(cards(a.page)).toHaveCount(1);
  await expect(cards(a.page).first()).toHaveAttribute('data-name', 'Maya');
  await cards(a.page).first().getByRole('button', { name: /devices of Maya/ }).click();
  await expect(a.page.getByTestId('device-orb')).toHaveCount(2);
});

test('a rename survives an immediate reload', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const link = await createRoom(a.page);
  await b.page.goto(link);
  await expect(cards(a.page)).toHaveCount(1);
  await cards(a.page).first().getByRole('button', { name: /^More for/ }).click();
  await a.page.getByRole('menuitem', { name: 'Rename' }).click();
  await a.page.getByLabel('New name').fill('Maya');
  await a.page.getByLabel('New name').press('Enter');
  await a.page.reload(); // no pause on purpose
  await expect(cards(a.page)).toHaveCount(1);
  await expect(cards(a.page).first()).toHaveAttribute('data-name', 'Maya');
});

/** Two devices pairing offline: no signaling or relay socket may open. */
async function offlinePair(browser: Browser, guestCode?: (real: string) => string) {
  const a = await device(browser);
  const b = await device(browser);
  const sockets: string[] = [];
  for (const d of [a, b])
    // Vite's own hot-reload socket (`?token=`) doesn't count; a Nostr or iroh relay's does.
    d.page.on('websocket', (ws) => !/[?&]token=/.test(ws.url()) && sockets.push(ws.url()));
  await a.page.goto('/');
  await a.page.getByRole('button', { name: 'Pair offline' }).click();
  await a.page.getByRole('button', { name: /I’ll show the code/ }).click();
  const code = (await a.page.getByTestId('room-code').textContent())!;
  await b.page.goto('/');
  await b.page.getByRole('button', { name: 'Pair offline' }).click();
  await b.page.getByLabel(/enter the code/i).fill(guestCode ? guestCode(code) : code);
  await b.page.getByRole('button', { name: 'Continue' }).click();
  return { a, b, sockets };
}

/** Passes one code from the page that shows it to the page that scans it; returns the code. */
async function pass(from: Page, to: Page) {
  const out = from.getByTestId('offline-out');
  await expect(out).toHaveValue(/^bloop1:/);
  const payload = await out.inputValue();
  await to.getByTestId('offline-in').fill(payload);
  await to.getByRole('button', { name: 'Continue' }).click();
  return payload;
}

test('two devices pair offline by trading codes, with no server, then send a file', async ({
  browser,
}) => {
  const { a, b, sockets } = await offlinePair(browser);
  const p1 = await pass(a.page, b.page); // host -> guest
  const p2 = await pass(b.page, a.page); // guest -> host
  expect(p2).not.toBe(p1);
  await expect(a.page.getByTestId('offline-out')).not.toHaveValue(p1);
  await pass(a.page, b.page); // host -> guest

  await expect(cards(a.page)).toHaveCount(1);
  await expect(cards(b.page)).toHaveCount(1);
  const fruitsOf = async (p: Page) => {
    await p.getByRole('button', { name: /^Security with/ }).click();
    return p.getByTestId('safety-code').locator('li').allInnerTexts();
  };
  const ea = await fruitsOf(a.page);
  expect(ea).toHaveLength(4);
  expect(ea).toEqual(await fruitsOf(b.page));

  await a.page.getByTestId('file-input').setInputFiles(bigFile('offline.bin', 5));
  await expect(b.page.getByTestId('save')).toBeVisible({ timeout: 60_000 });
  await a.page.getByLabel('Message or text to send').fill('over the air only');
  await a.page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(b.page.getByTestId('inbox-text')).toContainText('over the air only');
  expect(sockets).toEqual([]);
});

test('offline pairing refuses a wrong room code', async ({ browser }) => {
  const { a, b } = await offlinePair(browser, (real) => {
    const [w1, n, w2] = real.split('-');
    return `${w1 === 'tiger' ? 'zebra' : 'tiger'}-${n}-${w2}`;
  });
  await pass(a.page, b.page);
  await pass(b.page, a.page);
  await expect(a.page.getByRole('alert')).toContainText('doesn’t match');
  await expect(cards(a.page)).toHaveCount(0);
  await expect(cards(b.page)).toHaveCount(0);
});
