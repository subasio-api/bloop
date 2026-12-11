import { expect, test, type Browser } from '@playwright/test';
import { startNostrRelay } from './nostrRelay.ts';

// Two pages meet through a local Nostr relay instead of the Worker (item 63), with the real join
// approval, and the relay sees only ciphertext.

const WEB = `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`;
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, relay: string) {
  const ctx = await browser.newContext({
    viewport: { width: 1200, height: 900 },
    storageState: {
      cookies: [],
      origins: [
        {
          origin: WEB,
          localStorage: [
            { name: 'bloop-pref:onboarded', value: 'true' },
            { name: 'bloop-test-nostr', value: relay },
          ],
        },
      ],
    },
  });
  open.push(ctx);
  // The Worker is out of reach: if the room still works, Nostr carried it.
  await ctx.routeWebSocket(/\/parties\//, (ws) => ws.close());
  return ctx.newPage();
}

test('two pages connect through a Nostr relay that sees only ciphertext', async ({ browser }) => {
  const relay = await startNostrRelay();
  open.push(relay);
  const a = await device(browser, relay.url);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();

  const b = await device(browser, relay.url);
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

  // What the relay saw: signed events of Bloop's addressable kind, tagged with one random-looking
  // topic as their `d` and a 10-minute NIP-40 expiry, and content that is base64 ciphertext. No code,
  // no handshake, no names, no chat.
  const words = decodeURIComponent(new URL(a.url()).hash.slice(1)).split(/[-.]/);
  const name = (await a.getByTestId('person-card').innerText()).split('\n')[0];
  expect(relay.events.length).toBeGreaterThan(4);
  expect(new Set(relay.events.map((e) => e.pubkey)).size).toBeGreaterThanOrEqual(2);
  const topics = new Set(relay.events.map((e) => e.tags[0].join(':')));
  expect(topics.size).toBe(1);
  expect([...topics][0]).toMatch(/^d:[0-9a-f]{32}$/);
  for (const e of relay.events) {
    expect(e.kind).toBe(37571);
    expect(e.tags).toHaveLength(2);
    expect(e.tags[1]).toEqual(['expiration', String(e.created_at + 600)]);
    expect(e.content).toMatch(/^[A-Za-z0-9+/]+={0,2}$/);
  }
  // Each signer's events got newer every time, so the relay passed every one on (none replaced another).
  for (const pk of new Set(relay.events.map((e) => e.pubkey))) {
    const times = relay.events.filter((e) => e.pubkey === pk).map((e) => e.created_at);
    expect(times).toEqual([...new Set(times)].sort((x, y) => x - y));
  }
  // Every frame as the relay got it, with the random fields (ids, keys, signatures) and the sealed
  // contents taken out, plus each content's bytes decoded: none may hold anything readable.
  const frames = relay.captured.map((f) =>
    f.replace(/"(id|pubkey|sig)":"[0-9a-f]+"/g, '').replace(/"content":"[^"]*"/g, ''),
  );
  const contents = relay.events.map((e) => Buffer.from(e.content, 'base64').toString('latin1'));
  const seen = [...frames, ...contents].join('\n').toLowerCase();
  const plain = [...words, 'pake', 'sdp', 'candidate', 'approved', 'hello', 'fountain', 'relay'];
  if (name.length >= 4) plain.push(name.toLowerCase());
  for (const p of plain) expect(seen, `relay saw "${p}"`).not.toContain(p);
});

test('with no server the host keeps the seats: a reloaded guest or host is back without asking', async ({
  browser,
}) => {
  const relay = await startNostrRelay();
  open.push(relay);
  const a = await device(browser, relay.url);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  const b = await device(browser, relay.url);
  await b.goto(a.url());
  await a.getByTestId('join-request').getByRole('button', { name: 'Allow' }).click();
  await expect(b.getByTestId('person-card')).toHaveCount(1);

  await b.reload();
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(a.getByTestId('join-request')).toHaveCount(0);

  await a.reload();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  await expect(a.getByTestId('join-request')).toHaveCount(0);
  await expect(b.getByTestId('waiting')).toHaveCount(0);
});
