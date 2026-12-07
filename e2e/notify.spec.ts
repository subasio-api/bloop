// A12: "You have a bloop!" — levels, discreet mode, and permission only from the button.
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

interface Spy {
  __asked: number;
  __notes: { title: string; body?: string }[];
  __hidden: boolean;
}

/** A device whose notifications are only written down, and whose tab can pretend to be hidden. */
async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(() => {
    const spy = window as unknown as Spy;
    spy.__asked = 0;
    spy.__notes = [];
    spy.__hidden = false;
    class Recorded {
      static permission = sessionStorage.getItem('allowed') ? 'granted' : 'default';
      static async requestPermission() {
        spy.__asked++;
        sessionStorage.setItem('allowed', '1');
        return (Recorded.permission = 'granted');
      }
      constructor(title: string, options?: { body?: string }) {
        spy.__notes.push({ title, body: options?.body });
      }
      close() {}
    }
    Object.defineProperty(window, 'Notification', { value: Recorded, configurable: true });
    Object.defineProperty(Document.prototype, 'visibilityState', {
      get: () => (spy.__hidden ? 'hidden' : 'visible'),
    });
  });
  return ctx.newPage();
}

const notes = (page: Page) => page.evaluate(() => (window as unknown as Spy).__notes);
const asked = (page: Page) => page.evaluate(() => (window as unknown as Spy).__asked);
const clear = (page: Page) =>
  page.evaluate(() => void (window as unknown as Spy).__notes.splice(0));
const hide = (page: Page, hidden: boolean) =>
  page.evaluate((h) => {
    (window as unknown as Spy).__hidden = h;
    dispatchEvent(new Event('visibilitychange'));
  }, hidden);
const myName = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __bloop: { me: { name: string } } }).__bloop.me.name,
  );

async function pair(browser: Browser) {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return [a, b] as const;
}

async function chat(from: Page, to: Page, body: string) {
  await from.getByRole('textbox', { name: 'Chat message' }).fill(body);
  await from.getByRole('button', { name: 'Send chat message' }).click();
  await expect(to.getByTestId('chat-list')).toContainText(body);
}

async function snippet(from: Page, to: Page, body: string) {
  await from.getByLabel('Message or text to send').fill(body);
  await from.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(to.getByTestId('inbox-text').first()).toContainText(body);
}

const settings = (page: Page) => page.getByTestId('sound-toggle').click();

test('permission is asked only by the Allow notifications button', async ({ browser }) => {
  const [a, b] = await pair(browser);
  await snippet(a, b, 'before anything');
  await hide(b, true);
  await snippet(a, b, 'while hidden, not yet allowed');
  expect(await notes(b)).toEqual([]);
  await hide(b, false);
  await settings(b);
  await expect(b.getByRole('radio', { name: 'Limited' })).toBeChecked();
  await expect(b.getByRole('checkbox', { name: 'Discreet' })).toBeChecked();
  expect(await asked(b)).toBe(0);
  await b.getByRole('button', { name: 'Allow notifications' }).click();
  await expect(b.getByRole('button', { name: 'Allow notifications' })).toHaveCount(0);
  expect(await asked(b)).toBe(1);
  expect(await asked(a)).toBe(0);
});

test('Limited ignores plain chat, notifies a mention, and Discreet hides names', async ({
  browser,
}) => {
  const [a, b] = await pair(browser);
  await settings(b);
  await b.getByRole('button', { name: 'Allow notifications' }).click();
  await b.keyboard.press('Escape');
  const aName = await myName(a);
  const bName = await myName(b);

  // On screen: the popup inside the app, no system notification.
  await snippet(a, b, 'secret words');
  await expect(b.getByTestId('bloop-toast')).toContainText(`${aName} sent you text to copy`);
  await expect(b.getByTestId('bloop-toast')).not.toContainText('secret words');
  expect(await notes(b)).toEqual([]);
  await b.screenshot({ path: test.info().outputPath('toast.png') });
  await b.getByRole('button', { name: 'Close notification' }).click();
  await b.setViewportSize({ width: 390, height: 844 });
  await settings(b);
  await b.screenshot({ path: test.info().outputPath('settings-phone.png') });
  await b.keyboard.press('Escape');
  await b.setViewportSize({ width: 1280, height: 900 });

  await hide(b, true);
  await chat(a, b, 'just chatting');
  await expect(b.getByTestId('bloop-toast')).toHaveCount(0);
  expect(await notes(b)).toEqual([]);

  await chat(a, b, `@${bName} lunch?`);
  await expect.poll(() => notes(b)).toEqual([{ title: 'You have a bloop!' }]);
  await expect(b).toHaveTitle('(1) bloop');
  await hide(b, false);
  await expect(b).toHaveTitle('bloop');
  await clear(b);

  // Discreet off: names and the message show.
  await settings(b);
  await b.getByRole('checkbox', { name: 'Discreet' }).uncheck();
  await b.keyboard.press('Escape');
  await hide(b, true);
  await chat(a, b, `@${bName} again`);
  await expect
    .poll(() => notes(b))
    .toEqual([
      { title: 'You have a bloop!', body: `${aName} mentioned you in chat: @${bName} again` },
    ]);
  await hide(b, false);
  await clear(b);

  // All: plain chat counts too. None: nothing does. Both survive a reload.
  await settings(b);
  await b.getByRole('radio', { name: 'All' }).check();
  await b.keyboard.press('Escape');
  await hide(b, true);
  await chat(a, b, 'for everyone');
  await expect.poll(async () => (await notes(b)).length).toBe(1);
  await hide(b, false);
  await clear(b);

  await settings(b);
  await b.getByRole('radio', { name: 'None' }).check();
  await b.keyboard.press('Escape');
  await b.getByRole('button', { name: 'Close notification' }).click();
  await hide(b, true);
  await snippet(a, b, 'quiet please');
  await expect(b.getByTestId('bloop-toast')).toHaveCount(0);
  expect(await notes(b)).toEqual([]);
  await expect(b).toHaveTitle('bloop');

  await b.reload();
  await settings(b);
  await expect(b.getByRole('radio', { name: 'None' })).toBeChecked();
  await expect(b.getByRole('checkbox', { name: 'Discreet' })).not.toBeChecked();
});
