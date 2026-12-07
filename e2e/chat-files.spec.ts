import { expect, test, type Browser } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

test('chat text stays in Chat, snippets stay in Files, long text folds', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const chatBox = a.getByRole('textbox', { name: 'Chat message' });
  await chatBox.fill('only in chat');
  await a.getByRole('button', { name: 'Send chat message' }).click();
  await expect(b.getByTestId('chat-list')).toContainText('only in chat');
  await expect(b.getByTestId('inbox-text')).toHaveCount(0);

  await a.getByLabel('Message or text to send').fill('only a snippet');
  await a.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(b.getByTestId('inbox-text')).toContainText('only a snippet');
  await expect(b.getByTestId('chat-list')).not.toContainText('only a snippet');

  const long = 'w'.repeat(2000);
  await chatBox.fill(long);
  await a.getByRole('button', { name: 'Send chat message' }).click();
  const list = b.getByTestId('chat-list');
  await expect(list.getByRole('button', { name: 'Show more' })).toBeVisible();
  await expect(list).not.toContainText(long);
  await list.getByRole('button', { name: 'Show more' }).click();
  await expect(list).toContainText(long);
  await list.getByRole('button', { name: 'Show less' }).click();
  await expect(list).not.toContainText(long);
});
