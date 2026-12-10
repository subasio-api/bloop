import { expect, test, type Browser } from '@playwright/test';
import { startTracker } from './trackerServer.ts';

// Two pages meet through a local WebSocket tracker instead of the Worker (item 64), with the real
// join approval, and the tracker sees only ciphertext.

const WEB = `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`;
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, tracker: string) {
  const ctx = await browser.newContext({
    viewport: { width: 1200, height: 900 },
    storageState: {
      cookies: [],
      origins: [
        {
          origin: WEB,
          localStorage: [
            { name: 'bloop-pref:onboarded', value: 'true' },
            { name: 'bloop-test-trackers', value: tracker },
            // Only this tracker: not the suite's shared Nostr relay either.
            { name: 'bloop-test-nostr', value: '' },
          ],
        },
      ],
    },
  });
  open.push(ctx);
  // The Worker is out of reach: if the room still works, the tracker carried it.
  await ctx.routeWebSocket(/\/parties\//, (ws) => ws.close());
  return ctx.newPage();
}

test('two pages connect through a WebSocket tracker that sees only ciphertext', async ({
  browser,
}) => {
  const tracker = await startTracker();
  open.push(tracker);
  const a = await device(browser, tracker.url);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();

  const b = await device(browser, tracker.url);
  await b.goto(a.url());
  const request = a.getByTestId('join-request');
  await expect(request).toContainText('wants to join');
  await expect(b.getByTestId('waiting')).toBeVisible();
  await request.getByRole('button', { name: 'Allow' }).click();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);

  const secret = 'meet me by the fountain';
  await b.getByRole('textbox', { name: 'Chat message' }).fill(secret);
  await b.getByRole('button', { name: 'Send chat message' }).click();
  await expect(a.getByTestId('chat-list')).toContainText(secret);

  // What the tracker saw: announces in one swarm, and offers and answers whose `sdp` is base64
  // ciphertext. No code, no handshake, no names, no chat.
  const words = decodeURIComponent(new URL(a.url()).hash.slice(1)).split('-');
  const name = (await a.getByTestId('person-card').innerText()).split('\n')[0];
  const frames = tracker.captured.map((f) => JSON.parse(f) as Record<string, unknown>);
  expect(new Set(frames.map((f) => f.info_hash)).size).toBe(1);
  expect(new Set(frames.map((f) => f.peer_id)).size).toBeGreaterThanOrEqual(2);
  expect(tracker.bodies.length).toBeGreaterThan(4);
  for (const body of tracker.bodies) expect(body).toMatch(/^[A-Za-z0-9+/]+={0,2}$/);
  // Each frame with its random fields and sealed bodies taken out, plus each body's bytes decoded.
  const bare = tracker.captured.map((f) =>
    f
      .replace(/"(info_hash|peer_id|to_peer_id|offer_id)":"(?:[^"\\]|\\.)*"/g, '')
      .replace(/"sdp":"[^"]*"/g, ''),
  );
  const decoded = tracker.bodies.map((b) => Buffer.from(b, 'base64').toString('latin1'));
  const seen = [...bare, ...decoded].join('\n').toLowerCase();
  const plain = [...words, 'pake', 'candidate', 'approved', 'hello', 'fountain', 'relay'];
  if (name.length >= 4) plain.push(name.toLowerCase());
  for (const p of plain) expect(seen, `tracker saw "${p}"`).not.toContain(p);
});
