// Times the first screen of the built app: interactive in under 1 s on this machine (OVERNIGHT.md).
// Exits non-zero when it is slower. `npm run budget` builds first.
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';

const LIMIT_MS = 1000;
const RUNS = 5;
const dist = fileURLToPath(new URL('../web/dist/', import.meta.url));
const TYPES = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.webmanifest': 'application/manifest+json',
  '.woff2': 'font/woff2',
};

/** The two ways of arriving: what to wait for, and what tapping it must lead to. */
const VISITS = [
  { name: 'First visit', saved: {}, button: 'Next', then: 'text=Step 2 of 3' },
  {
    name: 'Returning visit',
    saved: { 'bloop-pref:onboarded': 'true' },
    button: 'Create Room',
    then: '[data-testid="wordmark"] >> nth=0',
    url: /\/r\//,
  },
];

const server = createServer(async (req, res) => {
  let file = join(dist, new URL(req.url, 'http://localhost').pathname);
  if (!file.startsWith(dist.endsWith(sep) ? dist : dist + sep) || !extname(file))
    file = join(dist, 'index.html');
  try {
    const body = await readFile(file);
    res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});

/** One cold load: milliseconds from navigation until the screen is drawn and the page is free to answer. */
async function load(browser, base, visit) {
  const context = await browser.newContext({ serviceWorkers: 'block' });
  try {
    await context.addInitScript(
      ({ saved, button }) => {
        for (const [k, v] of Object.entries(saved)) localStorage.setItem(k, v);
        const watch = new MutationObserver(() => {
          const found = [...document.querySelectorAll('button')].some((b) =>
            b.textContent.includes(button),
          );
          if (!found) return;
          watch.disconnect();
          requestAnimationFrame(() =>
            setTimeout(() => (window.__firstScreen = performance.now())),
          );
        });
        watch.observe(document, { childList: true, subtree: true });
      },
      { saved: visit.saved, button: visit.button },
    );
    const page = await context.newPage();
    await page.goto(base);
    await page.waitForFunction(() => window.__firstScreen, null, { timeout: 15_000 });
    const ms = await page.evaluate(() => window.__firstScreen);
    // A drawn button that does nothing would not be "interactive".
    await page.getByRole('button', { name: visit.button }).click();
    if (visit.url) await page.waitForURL(visit.url, { timeout: 15_000 });
    await page.waitForSelector(visit.then, { timeout: 15_000 });
    return ms;
  } finally {
    await context.close();
  }
}

await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const base = `http://localhost:${server.address().port}/`;
let browser;
try {
  browser = await chromium.launch();
  console.log(`\nFirst screen interactive (median of ${RUNS} cold loads)`);
  for (const visit of VISITS) {
    const times = [];
    for (let i = 0; i < RUNS; i++) times.push(await load(browser, base, visit));
    times.sort((a, b) => a - b);
    const median = times[Math.floor(RUNS / 2)];
    const ok = median < LIMIT_MS;
    console.log(
      `${ok ? 'ok  ' : 'OVER'} ${visit.name.padEnd(16)} ${Math.round(median)} ms` +
        `  (slowest ${Math.round(times.at(-1))} ms, limit ${LIMIT_MS} ms)`,
    );
    if (!ok) process.exitCode = 1;
  }
} finally {
  await browser?.close();
  server.closeAllConnections();
  server.close();
}
