// Captures the review screenshots into screenshots/{light,dark}/. Run: npm run shots
import { spawnSync } from 'node:child_process';

const r = spawnSync(
  'npx',
  ['playwright', 'test', 'shots', '--project=chromium', ...process.argv.slice(2)],
  {
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, SHOTS: 'screenshots' },
  },
);
process.exit(r.status ?? 1);
