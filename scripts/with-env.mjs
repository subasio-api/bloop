// Cross-platform "set env vars, then run a command": node with-env.mjs A=1 B=2 -- cmd args
import { spawnSync } from 'node:child_process';

const sep = process.argv.indexOf('--');
const env = { ...process.env };
for (const kv of process.argv.slice(2, sep)) {
  const i = kv.indexOf('=');
  env[kv.slice(0, i)] = kv.slice(i + 1);
}
const [cmd, ...args] = process.argv.slice(sep + 1);
const r = spawnSync(cmd, args, { stdio: 'inherit', env, shell: true });
process.exit(r.status ?? 1);
