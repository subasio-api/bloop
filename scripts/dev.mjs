// Starts the signaling Worker and the web app together. `node scripts/dev.mjs phone` serves HTTPS for phones.
import { spawn } from 'node:child_process';
const phone = process.argv[2] === 'phone';
const run = (args) => spawn('npm', args, { stdio: 'inherit', shell: true });
const procs = [
  run(['run', 'dev', '-w', 'signal']),
  run(['run', 'dev', '-w', 'web', '--', ...(phone ? ['--mode', 'phone'] : [])]),
];
const stop = () => procs.forEach((p) => p.kill());
process.on('SIGINT', stop);
procs.forEach((p) => p.on('exit', stop));
