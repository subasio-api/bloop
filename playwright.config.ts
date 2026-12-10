import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { defineConfig, devices } from '@playwright/test';

/** First path that exists, for browsers Playwright doesn't ship (Brave). */
const firstExisting = (paths: (string | undefined)[]) => paths.find((p) => p && existsSync(p));
const PF = process.env.ProgramFiles ?? 'C:/Program Files';
const PF86 = process.env['ProgramFiles(x86)'] ?? 'C:/Program Files (x86)';
const LOCAL = process.env.LOCALAPPDATA;
const under = (root: string | undefined, ...rest: string[]) => root && join(root, ...rest);
const BRAVE = firstExisting([
  process.env.BRAVE_PATH,
  under(PF, 'BraveSoftware', 'Brave-Browser', 'Application', 'brave.exe'),
  under(PF86, 'BraveSoftware', 'Brave-Browser', 'Application', 'brave.exe'),
  under(LOCAL, 'BraveSoftware', 'Brave-Browser', 'Application', 'brave.exe'),
  '/Applications/Brave Browser.app/Contents/MacOS/Brave Browser',
  '/usr/bin/brave-browser',
]);
const CHROME = firstExisting([
  under(PF, 'Google', 'Chrome', 'Application', 'chrome.exe'),
  under(PF86, 'Google', 'Chrome', 'Application', 'chrome.exe'),
  under(LOCAL, 'Google', 'Chrome', 'Application', 'chrome.exe'),
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/google-chrome',
]);
const EDGE = firstExisting([
  under(PF86, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
  under(PF, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
  '/usr/bin/microsoft-edge',
]);
// real-*.spec.ts needs installed browsers; human/ and bench/ have their own configs
// (npm run e2e:human, npm run bench).
const NOT_HERE = [/real-.*\.spec\.ts/, /human[\\/]/, /bench[\\/]/];
const realArgs = ['--disable-features=WebRtcHideLocalIpsWithMdns'];
// Real installed browsers, used only by `npm run e2e:real` (the specs named real-*.spec.ts).
const realProjects = [
  CHROME && { name: 'real-chrome', use: { ...devices['Desktop Chrome'], channel: 'chrome', launchOptions: { args: realArgs } } },
  EDGE && { name: 'real-msedge', use: { ...devices['Desktop Edge'], channel: 'msedge', launchOptions: { args: realArgs } } },
  BRAVE && { name: 'real-brave', use: { ...devices['Desktop Chrome'], launchOptions: { executablePath: BRAVE, args: realArgs } } },
].filter(Boolean) as NonNullable<Parameters<typeof defineConfig>[0]['projects']>;
if (!BRAVE) console.warn('bloop e2e: Brave not found, skipping real-brave');
if (!CHROME) console.warn('bloop e2e: Chrome not found, skipping real-chrome');

// Ports can be overridden (E2E_WEB_PORT, SIGNAL_PORT) when a stale dev server is squatting on the defaults.
const WEB = process.env.E2E_WEB_PORT ?? '5173';
const SIGNAL = process.env.SIGNAL_PORT ?? '8787';
const NOSTR = process.env.E2E_NOSTR_PORT ?? '7447';
const TRACKER = process.env.E2E_TRACKER_PORT ?? '7448';
const IROH = process.env.E2E_IROH_PORT ?? '7449';
// The Worker is off unless asked for (`--with-worker`): rooms meet over the local Nostr relay and tracker.
const NO_WORKER = process.env.E2E_WITH_WORKER !== '1';

export default defineConfig({
  testDir: 'e2e',
  // The default projects skip real-*.spec.ts; the real-* projects run only those.
  timeout: 120_000,
  expect: { timeout: 20_000 },
  workers: 1,
  use: {
    baseURL: `http://localhost:${WEB}`,
    // Most tests aren't about join approval: dev builds let their host say yes to everyone.
    // approval.spec.ts starts its contexts with an empty storageState to get the real behaviour.
    // NB: a spec giving its own storageState replaces all of this.
    storageState: {
      cookies: [],
      origins: [
        {
          origin: `http://localhost:${WEB}`,
          localStorage: [
            { name: 'bloop-test-autoallow', value: '1' },
            // The introduction was already seen; onboarding.spec.ts starts without this.
            { name: 'bloop-pref:onboarded', value: 'true' },
            // Most tests aren't about accepting files: their receivers turned "Ask me before receiving files"
            // off. accept.spec.ts (and the specs that start with an empty storageState) get the real default.
            { name: 'bloop-pref:askFirst', value: 'false' },
          ],
        },
      ],
    },
    trace: 'retain-on-failure',
  },
  projects: [
    {
      name: 'chromium',
      testIgnore: NOT_HERE,
      use: {
        ...devices['Desktop Chrome'],
        // Headless Chromium can't resolve its own mDNS host candidates between contexts.
        launchOptions: { args: ['--disable-features=WebRtcHideLocalIpsWithMdns'] },
      },
    },
    { name: 'firefox', testIgnore: NOT_HERE, use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', testIgnore: NOT_HERE, use: { ...devices['Desktop Safari'] } },
    ...realProjects.map((p) => ({ ...p, testMatch: /real-.*.spec.ts/ })),
  ],
  webServer: [
    // Without E2E_WITH_WORKER=1 the Worker stays stopped.
    ...(NO_WORKER
      ? []
      : [
          {
            command: `npm exec -w signal -- wrangler dev --port ${SIGNAL}`,
            port: Number(SIGNAL),
            reuseExistingServer: true,
            timeout: 120_000,
          },
        ]),
    // Every room also signals through a local Nostr relay and tracker, as built apps do through public ones.
    {
      command: `node e2e/signalServers.ts ${NOSTR} ${TRACKER}`,
      port: Number(NOSTR),
      reuseExistingServer: true,
    },
    // …and relays through a local iroh relay where the Worker doesn't (item 70), as built apps do through n0's.
    {
      command: `cargo run --quiet --example test_relay --manifest-path net/Cargo.toml -- ${IROH}`,
      port: Number(IROH),
      reuseExistingServer: true,
      // The first run builds it.
      timeout: 600_000,
    },
    {
      command: `npm run dev -w web -- --port ${WEB} --strictPort${WEB === '5173' ? '' : ' --bypass-lock'}`,
      port: Number(WEB),
      reuseExistingServer: true,
      env: {
        VITE_NOSTR_RELAYS: `ws://127.0.0.1:${NOSTR}`,
        VITE_TRACKERS: `ws://127.0.0.1:${TRACKER}`,
        VITE_IROH_RELAYS: `ws://127.0.0.1:${IROH}`,
      },
    },
  ],
});
