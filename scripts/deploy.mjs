// Owner-run deploys. Usage: node scripts/deploy.mjs signal | web
// Nothing here runs automatically; see DEPLOY.md.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';

const run = (cmd, args, env = {}) => {
  const r = spawnSync(cmd, args, {
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, ...env },
  });
  if (r.status !== 0) process.exit(r.status ?? 1);
};
const fail = (msg) => {
  console.error('\n' + msg + '\n');
  process.exit(1);
};

// Reads KEY=value lines from a file (web/.env.production.local) without extra dependencies.
function readEnvFile(path) {
  if (!existsSync(path)) return {};
  return Object.fromEntries(
    readFileSync(path, 'utf8')
      .split(/\r?\n/)
      .filter((l) => l.trim() && !l.trim().startsWith('#') && l.includes('='))
      .map((l) => [l.slice(0, l.indexOf('=')).trim(), l.slice(l.indexOf('=') + 1).trim()]),
  );
}

const target = process.argv[2];
if (target === 'signal') {
  run('npm', ['run', 'deploy', '-w', 'signal']);
} else if (target === 'web') {
  const file = readEnvFile('web/.env.production.local');
  const host = process.env.VITE_SIGNAL_HOST || file.VITE_SIGNAL_HOST;
  if (!host || host.includes('<')) {
    fail(
      'VITE_SIGNAL_HOST is not set. Put your deployed signal Worker host (no https://) in\n' +
        'web/.env.production.local, e.g. VITE_SIGNAL_HOST=bloop-signal.<account>.workers.dev',
    );
  }
  const project = process.env.PAGES_PROJECT || file.PAGES_PROJECT;
  if (!project || project.includes('<')) {
    fail('PAGES_PROJECT is not set. Pick a unique name like bloop-yourname (see DEPLOY.md).');
  }
  run('npm', ['run', 'build'], { VITE_SIGNAL_HOST: host });
  run('npx', ['wrangler', 'pages', 'deploy', 'web/dist', '--project-name', project]);
} else {
  fail('Usage: node scripts/deploy.mjs signal | web');
}
