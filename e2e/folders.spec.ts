// B3: a folder keeps its structure (500 files, all intact), a save never mixes into a folder that is
// there already (keeps both), and the queue extras: "Send this first", "Rename for this transfer",
// "Saved" receipts and "Send again". Unsafe paths are refused by unit tests (relPath, receiverFolders).
import { createHash, randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { AWKWARD_NAMES, tempDirs } from './fixtures.ts';

const dirs = tempDirs();
const open: { close(): Promise<void> }[] = [];
const logs: string[] = [];
test.afterEach(async () => {
  const info = test.info();
  if (info.status !== info.expectedStatus)
    await info.attach('console', { body: logs.join('\n'), contentType: 'text/plain' });
  logs.length = 0;
  await Promise.all(open.splice(0).map((c) => c.close()));
  dirs.remove();
});
test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** `askFirst`: the receiver's real default ("Ask me before receiving files" on). */
async function device(browser: Browser, name: string, askFirst = false) {
  const origin = `http://localhost:${process.env.E2E_WEB_PORT ?? '5173'}`;
  const localStorage = [
    { name: 'bloop-test-autoallow', value: '1' },
    { name: 'bloop-pref:onboarded', value: 'true' },
    ...(askFirst ? [] : [{ name: 'bloop-pref:askFirst', value: 'false' }]),
  ];
  const ctx = await browser.newContext({
    viewport: { width: 1280, height: 900 },
    storageState: { cookies: [], origins: [{ origin, localStorage }] },
  });
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  const page = await ctx.newPage();
  page.on('console', (m) => logs.push(`${name}: ${m.text()}`));
  return page;
}

async function pair(a: Page, b: Page) {
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
}

const sha = (b: Buffer) => createHash('sha256').update(b).digest('hex');

/** A folder `Trip` of `count` files at several depths, some with awkward names. Path inside `Trip` -> hash. */
function makeTrip(count: number) {
  const root = dirs.make();
  const want = new Map<string, string>();
  const names = AWKWARD_NAMES.filter((n) => !/%[0-9a-f]{2}/i.test(n));
  for (let i = 0; i < count; i++) {
    const folder = ['', 'day 1', 'day 1/photos [raw]', 'notes+drafts', 'résumé/a/b/c'][i % 5];
    const name = i < names.length ? names[i] : `file-${i}.bin`;
    mkdirSync(join(root, 'Trip', folder), { recursive: true });
    const data = randomBytes(1024 + (i % 7) * 512);
    writeFileSync(join(root, 'Trip', folder, name), data);
    want.set(folder ? `${folder}/${name}` : name, sha(data));
  }
  return { dir: join(root, 'Trip'), want };
}

/**
 * Lets "Save folder" save into a folder `chosen` in the page's private storage (OPFS), with a
 * folder `Trip` there already, so a save that wrote into it would show.
 */
const chooseOpfsFolder = (p: Page) =>
  p.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    const chosen = await root.getDirectoryHandle('chosen', { create: true });
    const old = await (await chosen.getDirectoryHandle('Trip', { create: true })).getFileHandle('keep.txt', { create: true });
    const w = await old.createWritable();
    await w.write('already here');
    await w.close();
    (window as unknown as { showDirectoryPicker: () => Promise<unknown> }).showDirectoryPicker = async () => chosen;
  });

/** Every file under `chosen/<top>` as path -> SHA-256. */
const savedUnder = (p: Page, top: string) =>
  p.evaluate(async (top) => {
    const root = await navigator.storage.getDirectory();
    const out: Record<string, string> = {};
    type Dir = FileSystemDirectoryHandle & { entries(): AsyncIterable<[string, FileSystemHandle]> };
    const walk = async (d: Dir, at: string) => {
      for await (const [name, h] of d.entries()) {
        const path = at ? `${at}/${name}` : name;
        if (h.kind === 'directory') await walk(h as Dir, path);
        else {
          const bytes = await (await (h as FileSystemFileHandle).getFile()).arrayBuffer();
          const hash = await crypto.subtle.digest('SHA-256', bytes);
          out[path] = [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, '0')).join('');
        }
      }
    };
    const chosen = await root.getDirectoryHandle('chosen');
    await walk((await chosen.getDirectoryHandle(top)) as Dir, '');
    return out;
  }, top);

test('a folder of 500 files arrives whole, keeps its folders, and is saved beside one with its name', async ({
  browser,
  browserName,
}) => {
  test.setTimeout(240_000);
  // Firefox takes about a second for each small file on any path (30 loose files: 44 s in
  // several-files.spec), so 500 would not fit its stage; it checks the same with 60.
  const count = browserName === 'firefox' ? 60 : 500;
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea');
  await pair(a, b);
  const trip = makeTrip(count);

  await a.getByTestId('folder-input').setInputFiles(trip.dir);
  // One card for the whole folder, not 500.
  const card = b.getByTestId('inbox-folder');
  await expect(card).toHaveCount(1, { timeout: 60_000 });
  await expect(card.getByTestId('folder-name')).toHaveText('Trip');
  await expect(card.getByTestId('folder-count')).toContainText(`${count} files`, { timeout: 120_000 });
  await expect(card.getByTestId('folder-save')).toBeVisible({ timeout: 180_000 });
  await expect(card.getByTestId('folder-progress')).toHaveText(`${count} of ${count} arrived`);
  await expect(b.getByTestId('inbox-file')).toHaveCount(0);

  await chooseOpfsFolder(b);
  await card.getByTestId('folder-save').click();
  await expect(card.getByTestId('folder-progress')).toHaveText('Saved', { timeout: 60_000 });

  // Every file, at its path, byte for byte; the folder that was there is untouched.
  expect(await savedUnder(b, 'Trip (1)')).toEqual(Object.fromEntries(trip.want));
  expect(Object.keys(await savedUnder(b, 'Trip'))).toEqual(['keep.txt']);
  // The sender sees the receipts.
  const sent = a.getByTestId('sent-folder');
  await expect(sent.getByTestId('sent-to')).toHaveAttribute('data-state', 'saved', { timeout: 30_000 });
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);
});

test('asked first, one Accept takes the whole folder, though its files are offered a few at a time', async ({
  browser,
}) => {
  test.setTimeout(180_000);
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea', true);
  await pair(a, b);
  // More than the 16 small files that are offered at once.
  const trip = makeTrip(40);
  await a.getByTestId('folder-input').setInputFiles(trip.dir);
  const card = b.getByTestId('inbox-folder');
  await expect(card.getByTestId('folder-progress')).toContainText('Sam wants to send you');
  await card.getByTestId('folder-accept').click();
  await expect(card.getByTestId('folder-count')).toContainText('40 files', { timeout: 120_000 });
  await expect(card.getByTestId('folder-save')).toBeVisible({ timeout: 120_000 });
  await expect(card.getByTestId('folder-progress')).toHaveText('40 of 40 arrived');
  await expect(card.getByTestId('folder-accept')).toHaveCount(0);
});

/** Six files over 1 MB: four are offered at once, two wait their turn. */
const six = () =>
  Array.from({ length: 6 }, (_, i) => ({
    name: `q${i}.bin`,
    mimeType: 'application/octet-stream',
    buffer: randomBytes(2 * 1024 * 1024),
  }));

test('send this first, rename for this transfer, a "Saved" receipt, and send again', async ({ browser }) => {
  test.setTimeout(180_000);
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Bea', true);
  await pair(a, b);
  await a.getByTestId('file-input').setInputFiles(six());

  // By the exact name: `q0.bin` is part of `renamed-q0.bin`.
  const offer = (name: string) => b.getByTestId('inbox-file').filter({ has: b.getByText(name, { exact: true }) });
  const sentCard = (name: string) =>
    a.getByTestId('sent-file').filter({ has: a.getByTestId('sent-name').getByText(name, { exact: true }) });
  for (const n of ['q0', 'q1', 'q2', 'q3']) await expect(offer(`${n}.bin`).getByTestId('accept-file')).toBeVisible();
  await expect(sentCard('q4.bin').getByTestId('sent-to')).toHaveAttribute('data-state', 'queued');
  await expect(sentCard('q5.bin').getByTestId('sent-to')).toHaveAttribute('data-state', 'queued');
  await expect(b.getByTestId('inbox-file')).toHaveCount(4);

  // Renamed while waiting its turn, and while waiting for Accept: the receiver sees the new name.
  for (const [from, to] of [
    ['q4.bin', 'renamed-q4.bin'],
    ['q0.bin', 'renamed-q0.bin'],
  ]) {
    await sentCard(from).getByTestId('rename').click();
    await a.getByTestId('rename-input').fill(to);
    await a.getByTestId('rename-input').press('Enter');
    await expect(sentCard(to)).toHaveCount(1);
  }
  await expect(offer('renamed-q0.bin')).toHaveCount(1);
  await expect(offer('q0.bin')).toHaveCount(0);

  // q5 goes before q4: the first free place is its.
  await sentCard('q5.bin').getByTestId('send-first').click();
  await offer('q1.bin').getByTestId('decline-file').click();
  await expect(offer('q5.bin')).toHaveCount(1);
  await b.waitForTimeout(500);
  await expect(offer('renamed-q4.bin')).toHaveCount(0);
  await offer('q2.bin').getByTestId('decline-file').click();
  await expect(offer('renamed-q4.bin')).toHaveCount(1);
  await expect(sentCard('q1.bin').getByTestId('sent-to')).toHaveAttribute('data-state', 'declined');

  // Accepted and saved under the new name: the sender gets the "Saved" receipt.
  await b.evaluate(() => {
    const w = window as unknown as { saveNames: string[]; showSaveFilePicker: unknown };
    w.saveNames = [];
    w.showSaveFilePicker = async ({ suggestedName }: { suggestedName: string }) => {
      w.saveNames.push(suggestedName);
      const root = await navigator.storage.getDirectory();
      return root.getFileHandle(`saved-${suggestedName}`, { create: true });
    };
  });
  const q0 = offer('renamed-q0.bin');
  await q0.getByTestId('accept-file').click();
  await q0.getByTestId('save').click({ timeout: 60_000 });
  await expect.poll(() => b.evaluate(() => (window as unknown as { saveNames: string[] }).saveNames)).toEqual(['renamed-q0.bin']);
  const done = sentCard('renamed-q0.bin');
  await expect(done.getByTestId('sent-to')).toHaveAttribute('data-state', 'saved', { timeout: 30_000 });
  await expect(done.getByTestId('rename')).toHaveCount(0);

  // Send again: the same file goes once more to whoever is picked, under its own name (the rename
  // was for that transfer only).
  await done.getByTestId('send-again').click();
  await expect(offer('q0.bin').getByTestId('accept-file')).toBeVisible({ timeout: 30_000 });
  await expect(sentCard('q0.bin')).toHaveCount(1);
  await expect(a.getByText(/Couldn’t send/)).toHaveCount(0);
});
