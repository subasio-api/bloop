import { defineConfig, devices } from '@playwright/test';

// Ports can be overridden (E2E_WEB_PORT, SIGNAL_PORT) when a stale dev server is squatting on the defaults.
const WEB = process.env.E2E_WEB_PORT ?? '5173';
const SIGNAL = process.env.SIGNAL_PORT ?? '8787';

export default defineConfig({
  testDir: 'e2e',
  timeout: 120_000,
  expect: { timeout: 20_000 },
  workers: 1,
  use: {
    baseURL: `http://localhost:${WEB}`,
    trace: 'retain-on-failure',
  },
  projects: [
    {
      name: 'chromium',
      use: {
        ...devices['Desktop Chrome'],
        // Headless Chromium can't resolve its own mDNS host candidates between contexts.
        launchOptions: { args: ['--disable-features=WebRtcHideLocalIpsWithMdns'] },
      },
    },
    { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
  webServer: [
    {
      command: `npm exec -w signal -- wrangler dev --port ${SIGNAL}`,
      port: Number(SIGNAL),
      reuseExistingServer: true,
      timeout: 120_000,
    },
    {
      command: `npm run dev -w web -- --port ${WEB} --strictPort${WEB === '5173' ? '' : ' --bypass-lock'}`,
      port: Number(WEB),
      reuseExistingServer: true,
    },
  ],
});
