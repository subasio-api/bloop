import { expect, test, type Browser, type Page } from '@playwright/test';
import { NO_WORKER } from './fixtures.ts';

// These tests use the real join approval: no auto-allow (the config's default storage state is replaced,
// keeping only "the introduction was already seen").
const REAL = {
  cookies: [],
  origins: [
    {
      origin: `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`,
      localStorage: [{ name: 'bloop-pref:onboarded', value: 'true' }],
    },
  ],
};

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, viewport = { width: 1200, height: 900 }) {
  const ctx = await browser.newContext({ viewport, storageState: REAL });
  open.push(ctx);
  return ctx.newPage();
}

const request = (p: Page) => p.getByTestId('join-request');
const cards = (p: Page) => p.getByTestId('person-card');

/** `host` makes a room. */
async function hosting(browser: Browser, viewport?: { width: number; height: number }) {
  const host = await device(browser, viewport);
  await host.goto('/');
  await host.getByRole('button', { name: 'Create Room' }).click();
  await expect(host.getByText('Waiting for someone to join')).toBeVisible();
  return host;
}

test('a newcomer waits, the host sees who is asking, and Allow lets them in', async ({
  browser,
}) => {
  const a = await hosting(browser);
  const b = await device(browser);
  await b.goto(a.url());
  await expect(request(a)).toContainText('wants to join');
  await expect(b.getByTestId('waiting')).toBeVisible();
  // Until the host says yes, nobody sees anybody and nothing can be sent.
  await expect(cards(a)).toHaveCount(0);
  await expect(cards(b)).toHaveCount(0);

  await request(a).getByRole('button', { name: 'Allow' }).click();
  await expect(cards(a)).toHaveCount(1);
  await expect(cards(b)).toHaveCount(1);
  await expect(b.getByTestId('waiting')).toHaveCount(0);
  await expect(request(a)).toHaveCount(0);
});

test('Deny means the newcomer is turned away and never sees the others', async ({ browser }) => {
  const a = await hosting(browser);
  const c = await device(browser);
  await c.goto(a.url());
  await request(a).getByRole('button', { name: 'Allow' }).click();
  await expect(cards(c)).toHaveCount(1);

  const b = await device(browser);
  await b.goto(a.url());
  await expect(request(a)).toHaveCount(1);
  // The other member is never told a stranger is knocking.
  await expect(request(c)).toHaveCount(0);
  await expect(cards(c)).toHaveCount(1);
  await expect(cards(b)).toHaveCount(0);

  await request(a).getByRole('button', { name: 'Deny' }).click();
  await expect(b.getByRole('alert')).toContainText('didn’t let you in');
  await expect(cards(b)).toHaveCount(0);
  await expect(cards(c)).toHaveCount(1);
  await expect(cards(a)).toHaveCount(1);
});

test('after Allow the newcomer meets the other members too', async ({ browser }) => {
  const a = await hosting(browser);
  const c = await device(browser);
  await c.goto(a.url());
  await request(a).getByRole('button', { name: 'Allow' }).click();
  await expect(cards(c)).toHaveCount(1);

  const b = await device(browser);
  await b.goto(a.url());
  await request(a).getByRole('button', { name: 'Allow' }).click();
  await expect(cards(b)).toHaveCount(2);
  await expect(cards(c)).toHaveCount(2);
  await expect(cards(a)).toHaveCount(2);
});

test('a locked room refuses a newcomer', async ({ browser }) => {
  const a = await hosting(browser);
  await a.getByRole('button', { name: 'Lock room' }).click();
  await expect(a.getByTestId('status')).toContainText('Locked');
  const b = await device(browser);
  await b.goto(a.url());
  await expect(b.getByRole('alert')).toContainText('locked');
  await expect(request(a)).toHaveCount(0);
});

test('a flood of join attempts from one address is throttled', async () => {
  test.skip(NO_WORKER, 'a limit per IP address is only the Worker’s; the host limits per key (item 65)');
  const port = process.env.SIGNAL_PORT ?? '8787';
  const room = `flood-${Math.floor(Math.random() * 1e6)}`;
  const codes: string[] = [];
  for (let i = 0; i < 7; i++) {
    codes.push(
      await new Promise<string>((resolve) => {
        const ws = new WebSocket(`ws://localhost:${port}/parties/room/${room}?mode=join&_pk=t${i}`);
        const timer = setTimeout(() => (ws.close(), resolve('timeout')), 5000);
        ws.onmessage = (e) => {
          const m = JSON.parse(String(e.data));
          if (m.t === 'error') {
            clearTimeout(timer);
            ws.close();
            resolve(m.code);
          }
        };
        ws.onerror = () => resolve('socket-error');
      }),
    );
  }
  // There's no such room, so every early try is told so; the sixth and seventh are throttled instead.
  expect(codes.slice(0, 5)).toEqual(Array(5).fill('no-room'));
  expect(codes.slice(5)).toEqual(['rate-limited', 'rate-limited']);
});

test('the host can allow a newcomer on a phone-sized screen', async ({ browser }) => {
  const a = await hosting(browser, { width: 390, height: 844 });
  const b = await device(browser);
  await b.goto(a.url());
  const box = request(a);
  await expect(box).toContainText('wants to join');
  await expect(box.getByRole('button', { name: 'Allow' })).toBeVisible();
  const r = await box.boundingBox();
  expect(r!.x).toBeGreaterThanOrEqual(0);
  expect(r!.x + r!.width).toBeLessThanOrEqual(390);
  await box.getByRole('button', { name: 'Allow' }).click();
  await expect(cards(b)).toHaveCount(1);
});
