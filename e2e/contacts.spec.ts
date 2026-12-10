import { expect, test, type Browser, type Page } from '@playwright/test';

// My people (item 88): someone met in a room is saved from their desk's menu, your own linked device is
// saved by itself, both are kept on the device (they survive a reload), and nothing about them reaches a server.
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser, name: string, frames: string[]) {
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  const page = await ctx.newPage();
  page.on('websocket', (ws) => ws.on('framesent', (f) => frames.push(String(f.payload))));
  return page;
}

async function room(a: Page, b: Page) {
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
}

async function myPeople(page: Page) {
  await page.goto('/people');
  await expect(page.getByRole('heading', { name: 'My people' })).toBeVisible();
  return page.getByRole('region', { name: 'Your people' });
}

test('Save to my people keeps someone from a room on this device, across a reload', async ({ browser }) => {
  const frames: string[] = [];
  const a = await device(browser, 'Sam', frames);
  const b = await device(browser, 'Alex', frames);

  await a.goto('/people');
  await expect(a.getByTestId('no-people')).toBeVisible();
  await room(a, b);

  await a.getByRole('button', { name: /^More for / }).click();
  await a.getByRole('menuitem', { name: 'Save to my people' }).click();
  await a.getByRole('button', { name: /^More for / }).click();
  await expect(a.getByRole('menuitem', { name: 'In my people' })).toBeVisible();
  await a.keyboard.press('Escape');

  const people = await myPeople(a);
  await expect(people.getByText('Alex')).toBeVisible();
  await expect(people.getByText('Met in a room')).toBeVisible();
  // Not checked (no safety code compared) and not trusted until you say so.
  await expect(people.getByText('Checked')).toHaveCount(0);
  await expect(people.getByRole('button', { name: 'Trust Alex', exact: true })).toHaveAttribute('aria-pressed', 'false');

  await a.reload();
  await expect(people.getByText('Alex')).toBeVisible();
  // B saved nobody.
  await expect((await myPeople(b)).getByText('Sam')).toHaveCount(0);

  for (const secret of ['Met in a room', 'pairSecret']) expect(frames.join('\n')).not.toContain(secret);
});

test('linking your own device saves it on both sides as checked and trusted', async ({ browser }) => {
  const frames: string[] = [];
  const a = await device(browser, 'Sam', frames);
  const b = await device(browser, 'Sam', frames);
  await room(a, b);

  await a.getByRole('button', { name: 'Link my device' }).click();
  const code = (await a.getByTestId('link-code').textContent())!.trim();
  await b.getByRole('button', { name: 'Link my device' }).click();
  await b.getByRole('button', { name: 'Enter a code' }).click();
  await b.getByLabel('Code from your other device').fill(code);
  await b.getByRole('button', { name: 'Link', exact: true }).click();
  await expect(a.getByTestId('person-card').getByText('You').first()).toBeVisible();
  await expect(b.getByTestId('person-card').getByText('You').first()).toBeVisible();

  for (const page of [a, b]) {
    const people = await myPeople(page);
    await expect(people.getByText('Your device')).toBeVisible();
    await expect(people.getByText('Checked')).toBeVisible();
    await expect(people.getByRole('button', { name: /^Stop trusting / })).toHaveAttribute('aria-pressed', 'true');
    await page.reload();
    await expect(people.getByText('Your device')).toBeVisible();
  }
});
