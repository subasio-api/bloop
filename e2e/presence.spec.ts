import { expect, test, type Browser, type Page } from '@playwright/test';
import { RENDEZVOUS_KIND, presenceD } from '../web/src/transport/nostr/rendezvousEvent.ts';
import { startNostrRelay } from './nostrRelay.ts';

// Presence (item 89): two people who saved each other see Offline, then Open now when the other opens bloop,
// then Offline when it closes, with no server of ours: only a Nostr relay, which sees random keys and
// equal-sized ciphertext, no names.
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string, relay: string) {
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(
    ([n, r]) => {
      if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
      localStorage.setItem('bloop-test-nostr', r);
    },
    [name, relay],
  );
  return { ctx, page: await ctx.newPage() };
}

async function saveEachOther(a: Page, b: Page) {
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  for (const page of [a, b]) {
    await page.getByRole('button', { name: /^More for / }).click();
    await page.getByRole('menuitem', { name: 'Save to my people' }).click();
    await page.getByRole('button', { name: /^More for / }).click();
    await expect(page.getByRole('menuitem', { name: 'In my people' })).toBeVisible();
    await page.keyboard.press('Escape');
  }
}

const status = async (page: Page) => {
  await page.goto('/people');
  return page.getByRole('region', { name: 'Your people' }).getByTestId('presence');
};

test('a saved person shows Offline, then Open now while their bloop is open, then Offline', async ({ browser }) => {
  const relay = await startNostrRelay();
  open.push(relay);
  // Long, unusual names: "Sam" turns up in base64 ciphertext by chance now and then.
  const a = await device(browser, 'Samwiseton', relay.url);
  const b = await device(browser, 'Alexandrite', relay.url);
  await saveEachOther(a.page, b.page);

  // Sam looks at My people while Alex has already left: Offline.
  await b.page.goto('about:blank');
  const alex = await status(a.page);
  await expect(alex).toHaveText('Offline');
  await expect(alex).toHaveAttribute('data-open', 'false');

  // Alex opens bloop (any screen): Open now, no reload on Sam's side.
  await b.page.goto('/');
  await expect(alex).toHaveText('Open now');
  await expect(alex).toHaveAttribute('data-open', 'true');

  // Alex closes it: Offline again, by the goodbye (not by waiting for the record to age).
  await b.page.goto('about:blank');
  await expect(alex).toHaveText('Offline');

  // And back.
  await b.page.goto('/');
  await expect(alex).toHaveText('Open now');

  // What the relay saw: sealed records of one size from random keys; no names.
  const events = relay.events.filter(
    (e) => e.kind === RENDEZVOUS_KIND && e.tags.some((t) => t[0] === 'd' && t[1] === presenceD(e.pubkey)),
  );
  expect(events.length).toBeGreaterThan(0);
  const sizes = new Set(events.map((e) => e.content.length));
  expect(sizes.size).toBe(1);
  const seen = relay.captured.join('\n');
  for (const secret of ['Alexandrite', 'Samwiseton', 'pairSecret']) expect(seen).not.toContain(secret);
});

test('a person you remove no longer shows a status', async ({ browser }) => {
  const relay = await startNostrRelay();
  open.push(relay);
  const a = await device(browser, 'Sam', relay.url);
  const b = await device(browser, 'Alex', relay.url);
  await saveEachOther(a.page, b.page);
  // Sam forgets Alex: nothing of Alex's is read any more.
  await a.page.goto('/people');
  await a.page.getByRole('button', { name: 'Remove Alex' }).click();
  await expect(a.page.getByTestId('no-people')).toBeVisible();
  await b.page.goto('/');
  await expect(a.page.getByTestId('presence')).toHaveCount(0);
});
