import { chromium, expect, test, type Browser, type BrowserType,type BrowserContext, type Locator, type Page } from '@playwright/test';
import {
  AWKWARD_NAMES,
  bigFile,
  freeGB,
  jpgBytes,
  makeTempDir,
  pdfBytes,
  pngBytes,
  writeSmall,
  type Fixture,
} from './fixtures.ts';
import { join } from 'node:path';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

// Runs in the installed browsers (Chrome, Edge, Brave) via `npm run e2e:real`. Files are real paths on disk.

const contexts: BrowserContext[] = [];
/** On-disk browser profiles made by this test: they can hold gigabytes, so they go when it ends. */
const profiles: string[] = [];
const remove = (path: string) => {
  try {
    rmSync(path, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  } catch (e) {
    console.warn(`bloop e2e: could not remove ${path}: ${String(e)}`);
  }
};
test.afterEach(async () => {
  await Promise.all(contexts.splice(0).map((c) => c.close()));
  profiles.splice(0).forEach(remove);
});

interface Pair {
  a: Page;
  b: Page;
  consoleErrors: string[];
}

/** `persistent`: real on-disk browser profiles, like normal (non-private) browsing. The default contexts are
 * ephemeral, like a private window, where Chromium keeps OPFS in memory and refuses multi-GB files. */
interface Persistent {
  type: BrowserType;
  options: Record<string, unknown>;
}

function newProfile(): string {
  const path = mkdtempSync(join(tmpdir(), 'bloop-profile-'));
  profiles.push(path);
  return path;
}

async function pair(browser: Browser, persistent?: Persistent): Promise<Pair> {
  const consoleErrors: string[] = [];
  const pages: Page[] = [];
  for (const who of ['a', 'b']) {
    const viewport = { width: 1200, height: 900 };
    const ctx = persistent
      ? await persistent.type.launchPersistentContext(newProfile(), {
          ...persistent.options,
          viewport,
        })
      : await browser.newContext({ viewport });
    contexts.push(ctx);
    // Persistent profiles don't take the config's storageState: say yes to joiners the same way.
    await ctx.addInitScript(() => {
      localStorage.setItem('bloop-test-autoallow', '1');
      localStorage.setItem('bloop-pref:onboarded', 'true');
      localStorage.setItem('bloop-pref:askFirst', 'false');
    });
    const p = await ctx.newPage();
    p.on('console', (m) => {
      if (m.type() === 'error') consoleErrors.push(`[${who}] ${m.text()}`);
    });
    p.on('pageerror', (e) => consoleErrors.push(`[${who}] pageerror: ${e.name}: ${e.message}`));
    pages.push(p);
  }
  const [a, b] = pages;
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return { a, b, consoleErrors };
}

/** The raw error and step from every failure card on a page, for a readable assertion message. */
async function failures(p: Page): Promise<string[]> {
  const cards = p.getByTestId('transfer-error');
  const out: string[] = [];
  for (let i = 0; i < (await cards.count()); i++) {
    const c = cards.nth(i);
    await c.locator('summary').click().catch(() => {});
    out.push(
      `${await c.innerText().catch(() => '?')} | step=${await c.getByTestId('error-step').textContent().catch(() => '?')} raw=${await c.getByTestId('error-raw').textContent().catch(() => '?')}`,
    );
  }
  return out;
}

/** Sends one picked file from `from` to `to` and waits until it is saved-ready, or fails with the raw details. */
async function transfer(p: Pair, from: Page, to: Page, f: Fixture, timeout = 120_000) {
  await from.getByTestId('file-input').setInputFiles(f.path);
  // The card shows the decoded name (A2): "Lab%20(x).pdf" is displayed as "Lab (x).pdf".
  let shown = f.name;
  try {
    shown = decodeURIComponent(f.name);
  } catch {
    /* not URL-escaped: show as is */
  }
  const card = to.getByTestId('inbox-file').filter({ hasText: shown });
  const done = card.getByRole('button', { name: /Save/ });
  const failed = (page: Page) => page.getByTestId('transfer-error').first();
  const winner = await Promise.race([
    done.waitFor({ timeout }).then(() => 'ok' as const),
    failed(from).waitFor({ timeout }).then(() => 'send-failed' as const),
    failed(to).waitFor({ timeout }).then(() => 'receive-failed' as const),
  ]).catch((e) => `timeout: ${e}`);
  if (winner !== 'ok') {
    const info = [...(await failures(from)), ...(await failures(to))];
    throw new Error(
      `${f.name} (${f.size} bytes) -> ${winner}\nfailure cards:\n${info.join('\n')}\nconsole:\n${p.consoleErrors.join('\n')}`,
    );
  }
}

let dir: string;
test.beforeAll(() => {
  dir = makeTempDir();
});
test.afterAll(() => remove(dir));

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'real browsers only');
});

test('2 MB PDF, PNG and JPG go both ways', async ({ browser }) => {
  const p = await pair(browser);
  const files = [
    writeSmall(dir, 'two-megabytes.pdf', pdfBytes(2 * 1024 * 1024)),
    writeSmall(dir, 'picture.png', pngBytes()),
    writeSmall(dir, 'photo.jpg', jpgBytes()),
  ];
  for (const f of files) {
    await transfer(p, p.a, p.b, f);
    await transfer(p, p.b, p.a, { ...f, name: f.name });
  }
});

test('awkward filenames survive', async ({ browser }) => {
  const p = await pair(browser);
  for (const name of AWKWARD_NAMES) {
    const f = writeSmall(dir, name, pdfBytes(40 * 1024));
    await transfer(p, p.a, p.b, f);
  }
});

test('20 MB PDF goes both ways', async ({ browser }) => {
  const p = await pair(browser);
  const f = writeSmall(dir, 'twenty-megabytes.pdf', pdfBytes(20 * 1024 * 1024));
  await transfer(p, p.a, p.b, f);
  await transfer(p, p.b, p.a, f);
});

test('300 MB file goes both ways', async ({ browser }) => {
  test.setTimeout(10 * 60_000);
  const p = await pair(browser);
  const path = join(dir, 'three-hundred.bin');
  await bigFile(path, 300 * 1024 * 1024);
  const f = { name: 'three-hundred.bin', path, size: 300 * 1024 * 1024 };
  await transfer(p, p.a, p.b, f, 5 * 60_000);
  await transfer(p, p.b, p.a, f, 5 * 60_000);
});

test('2 GB file (real chromium-family browsers, needs 10 GB free)', async ({
  browser,
  browserName,
  channel,
  launchOptions,
}) => {
  test.setTimeout(30 * 60_000);
  test.skip(browserName !== 'chromium', 'chromium-family only');
  test.skip(freeGB() < 10, 'under 10 GB free disk');
  // Normal browsing (on-disk profiles). A private window can't hold 2 GB in OPFS: see PROGRESS.md (A2).
  const p = await pair(browser, { type: chromium, options: { ...launchOptions, channel } });
  const path = join(dir, 'two-gb.bin');
  const size = 2 * 1024 ** 3;
  await bigFile(path, size);
  await transfer(p, p.a, p.b, { name: 'two-gb.bin', path, size }, 25 * 60_000);
});

test('10 GB file stays under 500 MB per page (real chromium-family browsers, needs 45 GB free)', async ({
  browser,
  browserName,
  channel,
  launchOptions,
}) => {
  // Too long for the 10-minute command limit (the file alone takes about 2 minutes to write, and the transfer
  // ran past 6 minutes with no failure): run it by hand with BLOOP_10GB=1 and `-g "stays under 500"`.
  test.setTimeout(45 * 60_000);
  test.skip(!process.env.BLOOP_10GB, 'set BLOOP_10GB=1 to run (over 10 minutes)');
  test.skip(browserName !== 'chromium', 'chromium-family only');
  test.skip(freeGB() < 45, 'under 45 GB free disk: the file, the receiver copy and the profiles need about 30 GB');
  const p = await pair(browser, { type: chromium, options: { ...launchOptions, channel } });
  // Highest JavaScript heap each page reaches while the file moves (the file itself goes through disk, not memory).
  const peaks = [0, 0];
  const sessions = await Promise.all(
    [p.a, p.b].map(async (page) => {
      const cdp = await page.context().newCDPSession(page);
      await cdp.send('Performance.enable');
      return cdp;
    }),
  );
  const sample = setInterval(() => {
    sessions.forEach((cdp, i) =>
      cdp
        .send('Performance.getMetrics')
        .then(({ metrics }) => {
          const used = metrics.find((m) => m.name === 'JSHeapUsedSize')?.value ?? 0;
          peaks[i] = Math.max(peaks[i], used);
        })
        .catch(() => {}),
    );
  }, 1000);
  try {
    const path = join(dir, 'ten-gb.bin');
    const size = 10 * 1024 ** 3;
    await bigFile(path, size);
    await transfer(p, p.a, p.b, { name: 'ten-gb.bin', path, size }, 40 * 60_000);
  } finally {
    clearInterval(sample);
  }
  console.log(`bloop e2e: 10 GB peak JS heap: sender ${(peaks[0] / 1048576).toFixed(0)} MB, receiver ${(peaks[1] / 1048576).toFixed(0)} MB`);
  for (const peak of peaks) expect(peak).toBeLessThan(500 * 1048576);
});

// ---- Other send paths (A2): drop anywhere, drop on a person, paste. The File is a real path-backed file
// from disk, handed to the page through a throwaway <input type=file>, then wrapped in a DataTransfer.

type Picked = Window & { __picked: File };

/** A real, path-backed File from disk, held on `window.__picked` so events can carry it. */
async function pickFromDisk(page: Page, path: string) {
  await page.evaluate(() => {
    document.getElementById('__pick')?.remove();
    const i = document.createElement('input');
    i.type = 'file';
    i.id = '__pick';
    i.style.display = 'none';
    document.body.append(i);
  });
  await page.locator('#__pick').setInputFiles(path);
  await page.evaluate(() => {
    const i = document.getElementById('__pick') as HTMLInputElement;
    (window as unknown as Picked).__picked = i.files![0];
  });
}

async function dropPicked(target: Locator) {
  await target.evaluate((el) => {
    const dt = new DataTransfer();
    dt.items.add((window as unknown as Picked).__picked);
    for (const type of ['dragenter', 'dragover', 'drop'])
      el.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
}

async function pastePicked(page: Page) {
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add((window as unknown as Picked).__picked);
    const ev = new ClipboardEvent('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(ev, 'clipboardData', { value: dt });
    document.body.dispatchEvent(ev);
  });
}

async function arrives(p: Pair, to: Page, f: Fixture, timeout = 60_000) {
  const card = to.getByTestId('inbox-file').filter({ hasText: f.name });
  const winner = await Promise.race([
    card.getByRole('button', { name: /Save/ }).waitFor({ timeout }).then(() => 'ok' as const),
    p.a.getByTestId('transfer-error').first().waitFor({ timeout }).then(() => 'send-failed' as const),
    to.getByTestId('transfer-error').first().waitFor({ timeout }).then(() => 'receive-failed' as const),
  ]).catch((e) => `timeout: ${e}`);
  if (winner !== 'ok') {
    const info = [...(await failures(p.a)), ...(await failures(to))];
    throw new Error(`${f.name} -> ${winner}\n${info.join('\n')}\nconsole:\n${p.consoleErrors.join('\n')}`);
  }
}

test('drop anywhere sends a real 2 MB PDF and a 20 MB PDF', async ({ browser }) => {
  const p = await pair(browser);
  for (const [name, mb] of [
    ['dropped-2mb.pdf', 2],
    ['dropped-20mb.pdf', 20],
  ] as const) {
    const f = writeSmall(dir, name, pdfBytes(mb * 1024 * 1024));
    await pickFromDisk(p.a, f.path);
    await dropPicked(p.a.locator('main'));
    await arrives(p, p.b, f);
  }
});

test('drop on a person sends a real PNG to them', async ({ browser }) => {
  const p = await pair(browser);
  const f = writeSmall(dir, 'dropped-on-person.png', pngBytes());
  await pickFromDisk(p.a, f.path);
  await dropPicked(p.a.getByTestId('person-card').first().getByRole('button', { name: /Tap to/ }));
  await arrives(p, p.b, f);
});

test('paste sends a real JPG after the Undo window', async ({ browser }) => {
  const p = await pair(browser);
  const f = writeSmall(dir, 'pasted-photo.jpg', jpgBytes());
  await pickFromDisk(p.a, f.path);
  await pastePicked(p.a);
  await expect(p.a.getByTestId('notice')).toContainText('Sending pasted-photo.jpg');
  await arrives(p, p.b, f, 30_000);
});
