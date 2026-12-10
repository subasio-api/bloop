// `npm run check:dev`: starts `npm run dev` and `dev:phone` in a terminal of their own and checks that
// nothing is left behind, after Ctrl+C and after `npm run stop`. Refuses to run while a bloop dev server
// is already up, so it never ends one that someone is using.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { isBusy } from './ports.mjs';
import { ROOT, devProcesses, killTree, listProcesses } from './procs.mjs';
import { openTerminal } from './terminal.mjs';

const pause = (ms) => new Promise((r) => setTimeout(r, ms));

/** The `dev` script itself, and the servers it started. */
function running() {
  const list = listProcesses();
  return [...list.filter((p) => /scripts[\\/]dev\.mjs/.test(p.command)), ...devProcesses(list)];
}

async function until(what, ready, seconds) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await pause(500))
    if (await ready()) return;
  const left = running().map((p) => `\n  ${p.pid} ${p.command.slice(0, 160)}`);
  throw new Error(`${what} did not happen in ${seconds} s.${left.join('')}`);
}

const PORTS = [5173, 7447, 7448, 7449];
const anyBusy = async () => (await Promise.all(PORTS.map(isBusy))).some(Boolean);
const gone = async () => !running().length && !(await anyBusy());

async function check(script, how, end) {
  const dir = mkdtempSync(join(tmpdir(), 'bloop-checkdev-'));
  const log = join(dir, 'dev.log');
  const terminal = openTerminal(`npm run ${script}`, ROOT, log);
  try {
    const up = () => /Ready on /.test(readFileSync(log, 'utf8'));
    await until(`${script} starting`, async () => (await isBusy(5173)) && up(), 90);
    end(terminal);
    await until(`Everything stopping after ${how}`, gone, 20);
    console.log(`ok: ${script}, ${how}: no processes left, ports 5173 and 7447 to 7449 free`);
  } finally {
    terminal.close();
    for (const p of running()) killTree(p.pid);
    await pause(500);
    rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  }
}

if (running().length || (await anyBusy())) {
  console.error('A server is already on these ports. Run "npm run stop", then try again.');
  process.exit(1);
}
for (const script of ['dev', 'dev:phone'])
  await check(script, 'Ctrl+C', (terminal) => terminal.ctrlC());
// The script dies without a chance to tidy up, as when it is ended from Task Manager.
await check('dev', 'a killed script and then npm run stop', () => {
  const dev = listProcesses().find((p) => /scripts[\\/]dev\.mjs/.test(p.command));
  process.kill(dev.pid, 'SIGKILL');
  execFileSync(process.execPath, [join(ROOT, 'scripts', 'stop.mjs')], { stdio: 'inherit' });
});
