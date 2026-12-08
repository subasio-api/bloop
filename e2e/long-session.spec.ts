// A long session: 50 files and plenty of chat between two devices, without memory piling up.
import { randomBytes } from 'node:crypto';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { privateMb } from './memory.ts';

const MB = 1024 * 1024;
const TRANSFERS = 50;
/** The first sample comes after this many, when everything loaded on demand has loaded. */
const WARM_UP = 10;
const FILE_MB = 3;
// Between the two samples each device sends and receives 60 MB. Holding on to files breaks these limits.
const PAGE_GROWTH_MB = 20;
const PROCESS_GROWTH_MB = 90;

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});
test.skip(({ browserName }) => browserName !== 'chromium', 'memory is read through Chromium');

async function device(browser: Browser) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  open.push(ctx);
  return ctx.newPage();
}

/** One page's own memory (JavaScript objects and byte buffers), after a full clean-up. */
async function pageMb(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  // The dev build records a timing entry for every render; the built app does not.
  await page.evaluate(() => performance.clearMeasures());
  await cdp.send('HeapProfiler.collectGarbage');
  await cdp.send('HeapProfiler.collectGarbage');
  const heap = await cdp.send('Runtime.getHeapUsage');
  await cdp.detach();
  return (heap.usedSize + heap.backingStorageSize) / MB;
}

/** Everything the page processes hold, which includes their workers. */
async function rendererMb(browser: Browser) {
  const cdp = await browser.newBrowserCDPSession();
  const { processInfo } = await cdp.send('SystemInfo.getProcessInfo');
  await cdp.detach();
  const ids = processInfo.filter((p) => p.type === 'renderer').map((p) => p.id);
  return [...(await privateMb(ids)).values()].reduce((a, b) => a + b, 0);
}

async function sample(browser: Browser, pages: Page[]) {
  const each: number[] = [];
  for (const page of pages) each.push(await pageMb(page));
  return { pages: each, renderers: await rendererMb(browser) };
}

test('50 transfers with chat leave memory about where it was', async ({ browser }) => {
  test.setTimeout(240_000);
  const a = await device(browser);
  const b = await device(browser);
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);

  const received = new Map<Page, number>();
  let early: Awaited<ReturnType<typeof sample>> | undefined;
  for (let i = 1; i <= TRANSFERS; i++) {
    const [from, to] = i % 2 ? [a, b] : [b, a];
    await from.getByRole('textbox', { name: 'Chat message' }).fill(`note ${i}.`);
    await from.getByRole('button', { name: 'Send chat message' }).click();
    await expect(to.getByTestId('chat-list')).toContainText(`note ${i}.`);

    await from.getByTestId('file-input').setInputFiles({
      name: `file-${i}.bin`,
      mimeType: 'application/octet-stream',
      buffer: randomBytes(FILE_MB * MB),
    });
    received.set(to, (received.get(to) ?? 0) + 1);
    // "Save" only appears once every byte arrived and the file's hash matched.
    await expect(to.getByTestId('save')).toHaveCount(received.get(to)!, { timeout: 60_000 });
    if (i === WARM_UP) early = await sample(browser, [a, b]);
  }
  const late = await sample(browser, [a, b]);

  const grown = late.pages.map((mb, i) => mb - early!.pages[i]);
  const processes = late.renderers - early!.renderers;
  const summary =
    `after ${WARM_UP} -> ${TRANSFERS} transfers: ` +
    late.pages
      .map((mb, i) => `page ${i + 1} ${early!.pages[i].toFixed(1)} -> ${mb.toFixed(1)} MB`)
      .join(', ') +
    `, page processes ${early!.renderers.toFixed(0)} -> ${late.renderers.toFixed(0)} MB`;
  console.log(summary);
  test.info().annotations.push({ type: 'memory', description: summary });
  for (const mb of grown) expect(mb, summary).toBeLessThan(PAGE_GROWTH_MB);
  expect(processes, summary).toBeLessThan(PROCESS_GROWTH_MB);
});
