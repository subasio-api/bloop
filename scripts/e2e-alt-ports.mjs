// Runs Playwright on spare ports (signal 8788, web 5174) when a stale dev server holds 8787 or 5173.
// Usage: node scripts/e2e-alt-ports.mjs <playwright args>
import { spawnSync } from 'node:child_process';

const r = spawnSync('npx', ['playwright', 'test', ...process.argv.slice(2)], {
  stdio: 'inherit',
  shell: true,
  env: {
    ...process.env,
    SIGNAL_PORT: '8788',
    E2E_WEB_PORT: '5174',
    // `shots` needs an output folder; default it so the screenshots spec runs here too.
    ...(process.argv.includes('shots') ? { SHOTS: process.env.SHOTS ?? 'screenshots' } : {}),
  },
});
process.exit(r.status ?? 1);
