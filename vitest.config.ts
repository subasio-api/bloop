import { defineConfig } from 'vitest/config';
export default defineConfig({
  test: { include: ['shared/src/**/*.test.ts', 'web/src/**/*.test.ts', 'signal/src/**/*.test.ts', 'scripts/**/*.test.ts'] },
});
