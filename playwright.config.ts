import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: 'e2e',
  timeout: 120_000,
  expect: { timeout: 20_000 },
  workers: 1,
  use: {
    baseURL: 'http://localhost:5173',
    trace: 'retain-on-failure',
    ...devices['Desktop Chrome'],
    // Headless Chromium can't resolve its own mDNS host candidates between contexts.
    launchOptions: { args: ['--disable-features=WebRtcHideLocalIpsWithMdns'] },
  },
  webServer: [
    { command: 'npm run dev -w signal', port: 8787, reuseExistingServer: true, timeout: 120_000 },
    {
      command: 'npm run dev -w web -- --port 5173 --strictPort',
      port: 5173,
      reuseExistingServer: true,
    },
  ],
});
