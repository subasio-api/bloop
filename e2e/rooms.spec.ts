// Saved rooms (H2): rooms this device was in stay on it, to rename, pin, forget and switch between.
import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

const saved = (p: Page) => p.getByTestId('saved-room');
const pathOf = (url: string) => new URL(url).pathname;

async function createRoom(p: Page) {
  await p.goto('/');
  await p.getByRole('button', { name: 'Create Room' }).click();
  await expect(p.getByTestId('room-header')).toBeVisible();
  // The address bar carries the secret once the room is made.
  await expect(p).toHaveURL(/\/r\/\d+#[a-z]+-[a-z]+\.[\w-]{22}$/);
  return p.url();
}

const home = (p: Page) => p.getByRole('button', { name: 'bloop home' }).click();

test('rooms are kept on this device; one can be renamed, pinned, forgotten and opened again', async ({ browser }) => {
  const a = await device(browser);
  const first = await createRoom(a);
  await home(a);
  await expect(saved(a)).toHaveCount(1);
  const second = await createRoom(a);
  await home(a);
  await expect(saved(a)).toHaveCount(2);
  // The most recently used room is first.
  await expect(saved(a).first()).toContainText(/Room/);

  // Rename the first room; the name is still there after a reload.
  const firstRow = saved(a).nth(1);
  await firstRow.getByRole('button', { name: /^Rename/ }).click();
  await a.getByTestId('room-name-input').fill('Kitchen');
  await a.getByTestId('room-name-input').press('Enter');
  await expect(saved(a).nth(1).getByTestId('saved-room-name')).toHaveText('Kitchen');
  await a.reload();
  await expect(saved(a)).toHaveCount(2);
  // Pinned rooms come first.
  await saved(a).nth(1).getByRole('button', { name: 'Pin Kitchen' }).click();
  await expect(saved(a).first().getByTestId('saved-room-name')).toHaveText('Kitchen');

  await saved(a).first().getByTestId('open-room').click();
  await expect(a.getByTestId('room-header')).toBeVisible();
  expect(pathOf(a.url())).toBe(pathOf(first));

  // From inside a room: the Rooms list switches to another (nothing is moving, so at once).
  await a.getByTestId('rooms-button').click();
  const dialog = a.getByRole('dialog');
  await expect(dialog.getByTestId('saved-room')).toHaveCount(2);
  await expect(dialog.getByTestId('saved-room').first()).toContainText('you are here');
  await dialog.getByTestId('open-room').click();
  await expect(a.getByTestId('room-header')).toBeVisible();
  expect(pathOf(a.url())).toBe(pathOf(second));

  await home(a);
  await saved(a).nth(1).getByRole('button', { name: /^Forget/ }).click();
  await expect(saved(a)).toHaveCount(1);
  await expect(saved(a).first().getByTestId('saved-room-name')).toHaveText('Kitchen');
});

test('a room joined from a link is kept too, with its secret', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  const link = await createRoom(a);
  await b.goto(link);
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await home(b);
  await expect(saved(b)).toHaveCount(1);
  await saved(b).first().getByTestId('open-room').click();
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  expect(b.url()).toBe(link);
});
