// A10: everything needed to send is on the first screen, on laptops and phones, in both themes.
import { expect, test, type Browser, type Locator, type Page } from '@playwright/test';

const SIZES = [
  { width: 1366, height: 768 },
  { width: 1440, height: 900 },
  { width: 390, height: 844 },
];

/** The element is wholly on screen without any scrolling. */
async function onScreen(page: Page, target: Locator) {
  await expect(target).toBeVisible();
  const size = page.viewportSize()!;
  await expect
    .poll(async () => {
      const b = (await target.boundingBox())!;
      const right = b.x + b.width;
      const bottom = b.y + b.height;
      return b.x >= -1 && b.y >= -1 && right <= size.width + 1 && bottom <= size.height + 1
        ? 'on screen'
        : `x ${b.x} y ${b.y} right ${right} bottom ${bottom}`;
    })
    .toBe('on screen');
}

const contexts: { close(): Promise<void> }[] = [];
// Left open, a dozen live rooms pile up and WebKit grinds to a halt part way through the file.
test.afterEach(async () => {
  await Promise.all(contexts.splice(0).map((c) => c.close()));
});

async function open(browser: Browser, viewport: (typeof SIZES)[number], theme: 'light' | 'dark') {
  const ctx = await browser.newContext({ viewport, colorScheme: theme });
  contexts.push(ctx);
  return ctx.newPage();
}

for (const theme of ['light', 'dark'] as const) {
  for (const size of SIZES) {
    test(`the send bar is on screen at ${size.width}x${size.height}, ${theme}`, async ({
      browser,
    }) => {
      const a = await open(browser, size, theme);
      const b = await open(browser, { width: 1200, height: 900 }, theme);
      await a.goto('/');
      await a.getByRole('button', { name: 'Create Room' }).click();
      await expect(a.getByText('Waiting for someone')).toBeVisible();
      await b.goto(a.url());
      await expect(a.getByTestId('person-card')).toHaveCount(1);

      // The very first visit, with the hint still showing, is the tightest.
      await expect(a.getByTestId('first-hint')).toBeVisible();
      const sendBar = a.getByRole('region', { name: 'Send files or text' });
      await onScreen(a, sendBar);
      const message = a.getByRole('textbox', { name: 'Message or text to send' });
      const chat = a.getByRole('textbox', { name: 'Chat message' });
      const tabs = a.getByRole('navigation', { name: 'Sections' });

      if (size.width >= 1024) {
        await onScreen(a, a.getByTestId('room-header'));
        await onScreen(a, a.getByTestId('scene'));
        await onScreen(a, a.getByRole('heading', { name: 'Sent and received' }));
        await onScreen(a, chat);
        await expect(tabs).toBeHidden();
      } else {
        await onScreen(a, tabs);
        // Chat is its own tab, with a count while you're elsewhere.
        await expect(chat).toBeHidden();
        await b.getByRole('textbox', { name: 'Chat message' }).fill('hello phone');
        await b.getByRole('textbox', { name: 'Chat message' }).press('Enter');
        await tabs.getByRole('button', { name: /^Chat 1 new/ }).click();
        await expect(a.getByText('hello phone')).toBeVisible();
        await onScreen(a, chat);
        // Files has the feed, and sending stays within reach there too.
        await b.getByRole('textbox', { name: 'Message or text to send' }).fill('a snippet');
        await b.getByRole('textbox', { name: 'Message or text to send' }).press('Enter');
        await tabs.getByRole('button', { name: /^Files 1 new/ }).click();
        await onScreen(a, a.getByTestId('inbox-text'));
        await onScreen(a, sendBar);
        await tabs.getByRole('button', { name: 'Room' }).click();
        await expect(a.getByTestId('person-card')).toBeVisible();
      }

      // The first send puts the hint away.
      await message.fill('hi');
      await message.press('Enter');
      await expect(a.getByTestId('first-hint')).toHaveCount(0);
      await onScreen(a, sendBar);
      await a.screenshot({ path: test.info().outputPath('fits.png') });
    });
  }
}
