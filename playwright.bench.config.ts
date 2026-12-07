import { defineConfig } from '@playwright/test';

// `npm run bench`: transfer speed between real installed browsers (see e2e/bench).
export default defineConfig({
  testDir: 'e2e/bench',
  timeout: 900_000,
  expect: { timeout: 30_000 },
  workers: 1,
  reporter: 'list',
});
