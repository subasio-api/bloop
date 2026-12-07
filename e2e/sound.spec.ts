import { expect, test, type Browser, type Page } from '@playwright/test';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** The stub tells the two files apart by the sum of their bytes. */
const sum = (name: string) =>
  readFileSync(`web/public/sounds/${name}.mp3`).reduce((total, byte) => total + byte, 0);
const NAMES: Record<number, string> = { [sum('bloop')]: 'bloop', [sum('bloop-soft')]: 'soft' };

/** A device whose AudioContext only writes down which file it was asked to play. */
async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  await ctx.addInitScript(() => {
    const played: number[] = [];
    const node = { connect() {}, gain: { value: 1 } };
    class Silent {
      state = 'running';
      destination = {};
      resume = async () => {};
      createGain = () => ({ ...node });
      createBuffer = () => ({});
      createBufferSource() {
        const source = {
          ...node,
          buffer: undefined as { sum?: number } | undefined,
          start() {
            if (source.buffer?.sum) played.push(source.buffer.sum);
          },
        };
        return source;
      }
      decodeAudioData = async (bytes: ArrayBuffer) => ({
        sum: new Uint8Array(bytes).reduce((total, byte) => total + byte, 0),
      });
    }
    Object.assign(window, { AudioContext: Silent, __played: played });
  });
  return ctx.newPage();
}

const played = async (page: Page) =>
  (await page.evaluate(() => (window as unknown as { __played: number[] }).__played)).map(
    (s) => NAMES[s],
  );

/** What was played since the last call, after the 1.5 s window has passed. */
async function hears(a: Page, b: Page, forA: string[], forB: string[]) {
  await expect.poll(() => played(a)).toEqual(forA);
  await expect.poll(() => played(b)).toEqual(forB);
  await a.waitForTimeout(1700);
  expect(await played(a)).toEqual(forA);
  expect(await played(b)).toEqual(forB);
  for (const p of [a, b])
    await p.evaluate(() => (window as unknown as { __played: number[] }).__played.splice(0));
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

test('each event plays its own bloop, and your own actions are silent', async ({ browser }) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  // Someone joined the host; the one joining hears nothing.
  await hears(a, b, ['soft'], []);

  await chat(a, b, 'hello there');
  await hears(a, b, [], ['soft']);

  await snippet(a, b, 'copy me');
  await hears(a, b, [], ['bloop']);

  const path = join(mkdtempSync(join(tmpdir(), 'bloop-sound-')), 'note.txt');
  writeFileSync(path, 'a small file');
  await a.locator('input[type=file]').first().setInputFiles(path);
  await expect(b.getByTestId('inbox-file')).toContainText('note.txt');
  // Received on one side, finished on the other.
  await hears(a, b, ['bloop'], ['bloop']);

  await a.getByRole('button', { name: /^More for/ }).click();
  await a.getByRole('menuitem', { name: /Request a file/ }).click();
  await a.getByTestId('request-send').click();
  await expect(b.getByTestId('inbox-ask')).toBeVisible();
  await hears(a, b, [], ['bloop']);

  // A burst is one bloop.
  await snippet(a, b, 'one');
  await snippet(a, b, 'two');
  await hears(a, b, [], ['bloop']);
});

test('sound settings: only things sent to me, off, and they survive a reload', async ({
  browser,
}) => {
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  await hears(a, b, ['soft'], []);

  await b.getByTestId('sound-toggle').click();
  await b.getByRole('checkbox', { name: 'Only for things sent to me' }).check();
  await b.keyboard.press('Escape');
  await chat(a, b, 'general chatter');
  await hears(a, b, [], []);
  const name = await b.evaluate(
    () => (window as unknown as { __bloop: { me: { name: string } } }).__bloop.me.name,
  );
  await chat(a, b, `@${name} look`);
  await hears(a, b, [], ['soft']);

  await b.getByTestId('sound-toggle').click();
  await b.getByRole('checkbox', { name: 'Play sounds' }).uncheck();
  await b.keyboard.press('Escape');
  await snippet(a, b, 'silent now');
  await hears(a, b, [], []);

  await b.reload();
  await b.getByTestId('sound-toggle').click();
  await expect(b.getByRole('checkbox', { name: 'Play sounds' })).not.toBeChecked();
  await expect(b.getByRole('checkbox', { name: 'Only for things sent to me' })).toBeChecked();
});
