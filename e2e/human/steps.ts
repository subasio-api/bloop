// What a person does, one step at a time, through the UI only.
import { writeFileSync } from 'node:fs';
import { expect, type TestInfo } from '@playwright/test';
import type { Person } from './harness.ts';

/** After a failure: what was on screen, what the console said, and the app's own connection report. */
export async function attachReport(p: Person, info: TestInfo) {
  const body = [
    `url: ${p.page.url()}`,
    '--- screen ---',
    await p.page
      .locator('body')
      .innerText({ timeout: 5000 })
      .catch((e) => String(e)),
    '--- console ---',
    ...p.console,
    '--- connection report ---',
    await p.page
      .evaluate(() =>
        (window as unknown as { __bloop?: { report(): string } }).__bloop?.report(),
      )
      .catch((e) => String(e)),
  ].join('\n');
  writeFileSync(info.outputPath(`${p.name}.txt`), body);
  await p.page.screenshot({ path: info.outputPath(`${p.name}.png`) }).catch(() => {});
}

/** Opens an address. A self-signed certificate gets the same clicks a person gives it. */
export async function visit(p: Person, url: string) {
  try {
    await p.page.goto(url);
  } catch (e) {
    if (!String(e).includes('ERR_CERT_')) throw e;
    await p.page.locator('#details-button').click();
    await p.page.locator('#proceed-link').click();
  }
}

/** The three first-launch screens, typing a name on the last one. */
export async function onboard(p: Person) {
  const intro = p.page.getByTestId('onboarding');
  await intro.getByRole('button', { name: 'Next' }).click();
  await intro.getByRole('button', { name: 'Next' }).click();
  await intro.getByLabel('Your name').fill(p.name);
  await intro.getByRole('button', { name: 'Get started' }).click();
}

/** Creates a room and returns what "Copy link" put on the clipboard. */
export async function createRoom(p: Person, url: string): Promise<string> {
  await visit(p, url);
  await onboard(p);
  await p.context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await p.page.getByRole('button', { name: 'Create Room' }).click();
  await p.page.getByRole('button', { name: 'Copy link' }).click();
  const link = await p.page.evaluate(() => navigator.clipboard.readText());
  // The words, then the room's 128-bit secret (22 base64url characters).
  expect(link).toMatch(/\/r\/\d+#[a-z]+-[a-z]+\.[A-Za-z0-9_-]{22}$/);
  return link;
}

export async function joinByLink(p: Person, link: string) {
  await visit(p, link);
  await onboard(p);
}

export const allow = (host: Person) =>
  host.page.getByTestId('join-request').getByRole('button', { name: 'Allow' }).click();

export const connectedCount = (p: Person, n: number) =>
  expect(p.page.getByTestId('status')).toContainText(`${n} connected`);

/** The chip on the other person's desk that says which way the data goes. */
export const route = (p: Person) => p.page.getByTestId('via');

/** Narrow windows show one section at a time: tap its tab, as a person would. */
export async function showTab(p: Person, tab: 'Room' | 'Files' | 'Chat') {
  const button = p.page.getByRole('navigation', { name: 'Sections' }).getByRole('button', {
    name: new RegExp(`^${tab}`),
  });
  if (await button.isVisible()) await button.click();
}

/** Picks a file in the send box; the other side presses Accept if asked, and the file arrives whole. */
export async function sendFile(from: Person, to: Person, path: string, name: string) {
  await showTab(from, 'Room');
  await showTab(to, 'Files');
  await from.page.getByTestId('file-input').setInputFiles(path);
  const card = to.page.getByTestId('inbox-file').filter({ hasText: name });
  await expect(card).toBeVisible();
  const accept = card.getByTestId('accept-file');
  const save = card.getByTestId('save');
  await expect(accept.or(save)).toBeVisible({ timeout: 90_000 });
  if (await accept.isVisible()) await accept.click();
  // "Save" only appears once every byte arrived and the file's hash matched.
  await expect(save).toBeVisible({ timeout: 90_000 });
}

export async function chat(from: Person, to: Person, text: string) {
  await showTab(from, 'Chat');
  await showTab(to, 'Chat');
  await from.page.getByLabel('Chat message', { exact: true }).fill(text);
  await from.page.getByRole('button', { name: 'Send chat message' }).click();
  await expect(to.page.getByTestId('chat-list')).toContainText(text);
}
