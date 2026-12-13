// Drop bundles (H2): files picked or dropped together are one drop. With "Ask me before receiving
// files" on, the receiver sees one card for the four of them and answers them with one click.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type Page } from '@playwright/test';

// The real default for accepting files: the suite's "askFirst off" is not set here.
const DEFAULTS = {
  cookies: [],
  origins: [
    {
      origin: `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`,
      localStorage: [
        { name: 'bloop-test-autoallow', value: '1' },
        { name: 'bloop-pref:onboarded', value: 'true' },
      ],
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

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, storageState: DEFAULTS });
  open.push(ctx);
  return ctx.newPage();
}

async function pair(browser: Browser) {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  return { a, b };
}

const files = (prefix: string, count: number) =>
  Array.from({ length: count }, (_, i) => ({
    name: `${prefix}-${i}.bin`,
    mimeType: 'application/octet-stream',
    buffer: randomBytes(150 * 1024),
  }));

test('four files dropped together come as one card, and Accept all takes every one', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await a.getByTestId('file-input').setInputFiles(files('drop', 4));
  const card = b.getByTestId('drop-card');
  await expect(card).toHaveCount(1);
  await expect(card).toContainText('sent 4 files');
  await expect(card.getByTestId('inbox-file')).toHaveCount(4);
  await expect(card.getByTestId('drop-progress')).toContainText('wants to send you 4 files');

  await card.getByTestId('drop-accept').click();
  await expect(card.getByTestId('save')).toHaveCount(4, { timeout: 60_000 });
  await expect(card.getByTestId('drop-progress')).toContainText('4 of 4 arrived');
  await expect(card.getByTestId('drop-accept')).toHaveCount(0);
});

test('Decline refuses the whole drop; a single file is still a file of its own', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await a.getByTestId('file-input').setInputFiles(files('no', 4));
  const card = b.getByTestId('drop-card');
  await expect(card.getByTestId('inbox-file')).toHaveCount(4);
  await card.getByTestId('drop-decline').click();
  await expect(card).toHaveCount(0);
  await expect(b.getByTestId('inbox-file')).toHaveCount(0);

  await a.getByTestId('file-input').setInputFiles(files('one', 1));
  await expect(b.getByTestId('inbox-file')).toHaveCount(1);
  await expect(b.getByTestId('drop-card')).toHaveCount(0);
});
