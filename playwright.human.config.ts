import { defineConfig } from '@playwright/test';

// "As a person": real installed browsers with their own default settings, the real `npm run dev`, and
// only the UI. Nothing from playwright.config.ts applies here (no flags, no storage state, no servers).
// Run with `npm run e2e:human`. HUMAN_HEADLESS=1 hides the windows.
export default defineConfig({
  testDir: 'e2e/human',
  timeout: 180_000,
  expect: { timeout: 30_000 },
  workers: 1,
  reporter: 'list',
});
