// A15: the built app works under its strict Content-Security-Policy. The other specs use the dev
// server, which has no policy, so this one builds the app and serves it with the deployed headers.
// Shared by csp.spec.ts (chromium, firefox) and real-csp.spec.ts (installed browsers).
import { expect, test, type Browser, type Page } from '@playwright/test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { build, preview, type PreviewServer } from 'vite';

export function cspTests() {
  const open: { close(): Promise<void> }[] = [];
  let server: PreviewServer;
  let out: string;
  let url: string;

  test.beforeAll(async () => {
    const root = resolve('web');
    const configFile = join(root, 'vite.config.ts');
    out = mkdtempSync(join(tmpdir(), 'bloop-e2e-csp-'));
    // Signal through the local test relays (the policy then allows them), never public ones: the
    // Worker stays stopped, and a public relay's mood must not decide this spec.
    process.env.VITE_NOSTR_RELAYS = `ws://127.0.0.1:${process.env.E2E_NOSTR_PORT ?? '7447'}`;
    process.env.VITE_IROH_RELAYS = `ws://127.0.0.1:${process.env.E2E_IROH_PORT ?? '7449'}`;
    await build({ root, configFile, logLevel: 'error', build: { outDir: out, emptyOutDir: true } });
    server = await preview({
      root,
      configFile,
      logLevel: 'error',
      build: { outDir: out },
      preview: { port: 4373 },
    });
    url = server.resolvedUrls!.local[0];
  });
  test.afterEach(async () => {
    await Promise.all(open.splice(0).map((c) => c.close()));
  });
  test.afterAll(async () => {
    await server?.close();
    if (out) rmSync(out, { recursive: true, force: true });
  });

  /** A new person on the built app. `blocked` collects everything the policy refused. */
  async function device(browser: Browser, blocked: string[]) {
    const ctx = await browser.newContext({
      baseURL: url,
      viewport: { width: 1280, height: 900 },
      storageState: { cookies: [], origins: [] },
    });
    open.push(ctx);
    await ctx.addInitScript(() => {
      // Chromium's "choose where to save" window can't be driven by a test: take the download path.
      delete (window as { showSaveFilePicker?: unknown }).showSaveFilePicker;
      document.addEventListener('securitypolicyviolation', (e) =>
        console.error(`Content-Security-Policy blocked ${e.violatedDirective} ${e.blockedURI}`),
      );
    });
    // Workers report only to the console, so listen there rather than to the page event alone.
    ctx.on('console', (m) => {
      if (/content.security.policy/i.test(m.text())) blocked.push(m.text());
    });
    const page = await ctx.newPage();
    await page.goto('/');
    await page.getByTestId('onboarding').getByRole('button', { name: 'Skip' }).click();
    return page;
  }

  const loaded = (page: Page, alt: string) =>
    expect
      .poll(() => page.getByAltText(alt).evaluate((i: HTMLImageElement) => i.naturalWidth))
      .toBeGreaterThan(0);

  test('pairing, a file, QR codes, the scanner, settings and a game: nothing is blocked', async ({
    browser,
  }, info) => {
    const blocked: string[] = [];
    const a = await device(browser, blocked);
    const response = await a.request.get('/');
    expect(response.headers()['content-security-policy']).toContain("default-src 'none'");
    // Again from the service worker's cache, once it has taken over.
    await a.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
    await a.reload();
    // The theme script still runs, now that it is a file of its own.
    await expect(a.locator('html')).toHaveAttribute('data-theme', /light|dark/);

    await a.getByRole('button', { name: 'Create Room' }).click();
    const b = await device(browser, blocked);
    await b.goto(a.url());
    await a.getByTestId('join-request').getByRole('button', { name: 'Allow' }).click();
    await expect(a.getByTestId('person-card')).toHaveCount(1);
    await expect(b.getByTestId('person-card')).toHaveCount(1);

    // The storage worker, the hashing wasm and a blob download.
    mkdirSync(info.outputDir, { recursive: true });
    const file = join(info.outputDir, 'policy.txt');
    writeFileSync(file, 'sent under a strict policy\n'.repeat(1000));
    await a.getByTestId('file-input').setInputFiles(file);
    // A new device asks before receiving from someone who isn't its own linked device.
    await b.getByTestId('accept-file').click();
    const download = b.waitForEvent('download');
    await b.getByTestId('save').click();
    expect((await download).suggestedFilename()).toBe('policy.txt');

    await a.getByTitle('Show a QR code to join').click();
    await loaded(a, 'QR code for this room');
    await a.getByRole('button', { name: 'Done' }).click();

    await a.getByRole('button', { name: 'Link my device' }).click();
    await loaded(a, 'Link code');
    await a.getByRole('button', { name: 'Enter a code' }).click();
    // The scanner starts its worker even where there is no camera to read from.
    await a.getByRole('button', { name: 'Scan with camera' }).click();
    await a.waitForTimeout(1500);
    await a.keyboard.press('Escape');

    await a.getByTestId('settings').click();
    await a.getByRole('button', { name: 'Open connection test' }).click();
    await expect(a.getByText('Test finished.')).toBeVisible({ timeout: 30_000 });
    await a.keyboard.press('Escape');

    await a.getByRole('button', { name: 'Decorate' }).click();
    await a.getByRole('button', { name: 'Decorate' }).click();
    await a.getByRole('button', { name: 'Games' }).click();
    await a.getByRole('button', { name: /Tic-tac-toe/ }).click();
    await b.getByRole('alertdialog').getByRole('button', { name: 'Accept' }).click();
    await expect(a.getByTestId('ttt-status')).toBeVisible();

    expect(blocked).toEqual([]);
  });

  test('the policy is enforced: an inline script and an outside request are refused', async ({
    browser,
  }) => {
    const blocked: string[] = [];
    const page = await device(browser, blocked);
    const ran = await page.evaluate(() => {
      const s = document.createElement('script');
      s.textContent = 'window.__injected = true';
      document.head.append(s);
      return '__injected' in window;
    });
    expect(ran).toBe(false);
    const reached = await page.evaluate(() =>
      fetch('https://example.com/', { mode: 'no-cors' }).then(
        () => true,
        () => false,
      ),
    );
    expect(reached).toBe(false);
    await expect.poll(() => blocked.length).toBeGreaterThanOrEqual(2);
  });
}
