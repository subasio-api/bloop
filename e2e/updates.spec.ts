// A15: the "new version" popup (with a stand-in waiting service worker) and the Install button.
import { expect, test, type Browser, type BrowserContextOptions, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser, options: BrowserContextOptions = {}) {
  const ctx = await browser.newContext(options);
  open.push(ctx);
  return ctx.newPage();
}

/** The dev server has no service worker: pretend one has a newer version waiting. */
const waitingVersion = (page: Page) =>
  page.addInitScript(() => {
    const waiting = Object.assign(new EventTarget(), {
      state: 'installed',
      postMessage(message: { type: string }) {
        sessionStorage.setItem('told', message.type);
        this.state = 'activated';
        this.dispatchEvent(new Event('statechange'));
      },
    });
    const reg = Object.assign(new EventTarget(), {
      waiting: sessionStorage.getItem('told') ? null : waiting,
      active: {},
      installing: null,
      update: async () => {},
    });
    Object.defineProperty(navigator, 'serviceWorker', {
      value: Object.assign(new EventTarget(), {
        controller: {},
        getRegistration: async () => reg,
        register: async () => reg,
      }),
    });
  });

const told = (page: Page) => page.evaluate(() => sessionStorage.getItem('told'));
const toast = (page: Page) => page.getByTestId('update-toast');

test('a waiting version is offered, and Update switches to it', async ({ browser }) => {
  const page = await device(browser);
  await waitingVersion(page);
  await page.goto('/');
  await expect(toast(page)).toContainText('A new version of bloop is ready');
  expect(await told(page)).toBeNull();
  await toast(page).getByRole('button', { name: 'Update', exact: true }).click();
  await expect.poll(() => told(page)).toBe('SKIP_WAITING');
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  await expect(toast(page)).toHaveCount(0);
});

test('Update later closes the popup and Settings still offers it', async ({ browser }) => {
  const page = await device(browser);
  await waitingVersion(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Update later' }).click();
  await expect(toast(page)).toHaveCount(0);
  await page.getByTestId('settings').click();
  const about = page.getByRole('region', { name: 'About' });
  await about.getByRole('button', { name: 'Update', exact: true }).click();
  await expect.poll(() => told(page)).toBe('SKIP_WAITING');
});

test('no update is offered while a file is on its way', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await waitingVersion(a);
  await waitingVersion(b);
  await b.addInitScript(() => localStorage.setItem('bloop-pref:askFirst', 'true'));
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  await expect(toast(a)).toBeVisible();
  await expect(toast(b)).toBeVisible();

  await a.evaluate(() =>
    (
      window as unknown as { __bloop: { sendFiles(files: File[]): Promise<void> } }
    ).__bloop.sendFiles([new File(['hello'], 'note.txt', { type: 'text/plain' })]),
  );
  // Waiting for Accept: both sides are in the middle of a transfer.
  await expect(b.getByRole('button', { name: 'Accept', exact: true })).toBeVisible();
  await expect(toast(a)).toHaveCount(0);
  await expect(toast(b)).toHaveCount(0);

  await b.getByRole('button', { name: 'Accept', exact: true }).click();
  await expect(toast(a)).toBeVisible();
  await expect(toast(b)).toContainText('Save your received files first');
});

const offerInstall = (page: Page) =>
  page.evaluate(() => {
    dispatchEvent(
      Object.assign(new Event('beforeinstallprompt', { cancelable: true }), {
        prompt: async () => sessionStorage.setItem('prompted', 'yes'),
      }),
    );
  });
const install = (page: Page) => page.getByRole('button', { name: 'Install bloop' });

test('Install bloop appears only when the browser offers it', async ({ browser }) => {
  const page = await device(browser);
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  await expect(install(page)).toHaveCount(0);
  await offerInstall(page);
  await install(page).click();
  expect(await page.evaluate(() => sessionStorage.getItem('prompted'))).toBe('yes');
  await expect(install(page)).toHaveCount(0);
});

const IPHONE = {
  userAgent:
    'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1',
  viewport: { width: 390, height: 844 },
};

test('iPhone gets short steps instead', async ({ browser }) => {
  const page = await device(browser, IPHONE);
  await page.goto('/');
  await install(page).click();
  await expect(page.getByTestId('install-guide')).toContainText('Add to Home Screen');
});

test('an installed app never shows Install', async ({ browser }) => {
  const page = await device(browser, IPHONE);
  await page.addInitScript(() => Object.defineProperty(navigator, 'standalone', { value: true }));
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Create Room' })).toBeVisible();
  await offerInstall(page);
  await expect(install(page)).toHaveCount(0);
});
