// `npm run test:quick [-- <spec filter>]`  unit tests and the chromium browser tests (the Worker is
//                                          stopped; add --with-worker to start it).
// `npm run test:full [-- <stage>]`         everything. One stage fits in a 10-minute command.
// Output is failures and a summary. Dev servers are stopped before and after.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { isBusy } from './ports.mjs';
import { ROOT, killTree } from './procs.mjs';

const MINUTE = 60_000;
/** Longest a stage may take, just under the 10 minutes a single command gets. */
const STAGE_MS = 9.5 * MINUTE;
const RESULTS = join(ROOT, '.test-full.json');

const unit = 'npx vitest run --reporter=dot --silent';
/** The Rust connectivity crate (`net/`). It includes two endpoints connecting over loopback. */
const rust = 'cargo test --quiet --manifest-path net/Cargo.toml';
/** The two big transfers (1 GiB, 10,000 files) take about 6 minutes, so they get their own stage. */
const BIG = [
  'one_gibibyte_arrives_with_flat_memory',
  'ten_thousand_small_files_arrive_in_their_folders',
];
const rustBig = `${rust} --test transfer -- --exact ${BIG.join(' ')}`;
const rustRest = `${rust} -- ${BIG.map((name) => `--skip ${name}`).join(' ')}`;
/** The file layer (`filelayer/`), with the test vectors it shares with its WebAssembly build. */
const fileLayer = 'cargo test --quiet --manifest-path filelayer/Cargo.toml';
const playwright = (...args) => ({ playwright: args });
const shards = (project, n) =>
  Object.fromEntries(
    Array.from({ length: n }, (_, i) => [
      `${project}-${i + 1}`,
      [playwright(`--project=${project}`, `--shard=${i + 1}/${n}`)],
    ]),
  );

const FULL = {
  base: ['npm run -s lint', unit, fileLayer, rustRest, 'npm run -s build', 'npm run -s check:dev'],
  'rust-big': [rustBig],
  ...shards('chromium', 3),
  ...shards('firefox', 3),
  webkit: [playwright('--project=webkit')],
  'real-msedge': [playwright('--project=real-msedge')],
  'real-brave': [playwright('--project=real-brave')],
  // Real Edge and Brave, each spec file starting its own `npm run dev`: about 12 minutes in all, so two
  // stages (approval, failures, self-test ~5.5 min; connecting both ways and the 2 GB file ~6.5 min).
  human: [playwright('-c', 'playwright.human.config.ts', 'approval', 'failures', 'selftest')],
  'human-2': [playwright('-c', 'playwright.human.config.ts', 'connect', 'big')],
  // Its printed numbers are the point, so it keeps the normal reporter.
  bench: [{ ...playwright('-c', 'playwright.bench.config.ts'), loud: true }],
};

/** Runs one command with a time limit. Its output is kept, not shown. */
function run(step, ms) {
  const options = { cwd: ROOT, detached: process.platform !== 'win32' };
  const child =
    typeof step === 'string'
      ? spawn(step, { ...options, shell: true })
      : spawn(
          process.execPath,
          [
            join(ROOT, 'node_modules', '@playwright', 'test', 'cli.js'),
            'test',
            ...(step.loud ? [] : ['--reporter=./scripts/quiet-reporter.mjs']),
            // Ends a little early, so there is still a report.
            `--global-timeout=${Math.max(MINUTE, ms - MINUTE / 2)}`,
            ...step.playwright,
          ],
          options,
        );
  return new Promise((resolve) => {
    let output = '';
    for (const stream of [child.stdout, child.stderr]) stream.on('data', (d) => (output += d));
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      killTree(child.pid);
    }, ms);
    child.on('exit', (code) => {
      clearTimeout(timer);
      // Let the last output arrive, without waiting for anything left holding the pipe.
      setTimeout(() => {
        child.stdout.destroy();
        child.stderr.destroy();
        resolve({ ok: code === 0 && !timedOut, timedOut, output });
      }, 500);
    });
  });
}

async function stopServers() {
  execFileSync(process.execPath, [join(ROOT, 'scripts', 'stop.mjs')], { stdio: 'ignore' });
}

/** The browser tests reuse whatever answers on these ports, so it must not be something else. */
async function portsAreFree() {
  for (const port of [8787, 5173, 7447, 7448, 7449])
    if (await isBusy(port)) {
      console.log(`FAIL port ${port} is taken by something that isn't bloop. Free it and retry.`);
      return false;
    }
  return true;
}

async function stage(name, steps) {
  const started = Date.now();
  await stopServers();
  let ok = await portsAreFree();
  const left = () => Math.max(1000, STAGE_MS - (Date.now() - started));
  const attempt = async (step) => {
    const label = typeof step === 'string' ? step : `playwright ${step.playwright.join(' ')}`;
    const result = await run(step, left());
    const lines = result.output.trimEnd().split('\n');
    if (typeof step !== 'string') console.log(lines.slice(-150).join('\n'));
    else if (!result.ok) console.log(lines.slice(-40).join('\n'));
    if (result.timedOut) console.log(`TIMED OUT: ${label}`);
    else if (!result.ok) console.log(`FAIL: ${label}`);
    return result;
  };
  for (const step of ok ? steps : []) {
    let result = await attempt(step);
    if (!result.ok && !result.timedOut && step.alone) {
      console.log('Running the failures once more, one at a time.');
      result = await attempt(step.alone);
    }
    ok &&= result.ok;
    if (result.timedOut) break;
  }
  await stopServers();
  const seconds = Math.round((Date.now() - started) / 1000);
  console.log(`== ${name}: ${ok ? 'passed' : 'FAILED'} (${seconds} s)`);
  return ok;
}

function record(name, ok) {
  const results = existsSync(RESULTS) ? JSON.parse(readFileSync(RESULTS, 'utf8')) : {};
  const commit = execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: ROOT });
  results[name] = { ok, commit: String(commit).trim() };
  writeFileSync(RESULTS, JSON.stringify(results, null, 2) + '\n');
  return results;
}

const [mode, ...rest] = process.argv.slice(2);
// The browser tests run with the Worker stopped (rooms meet over Nostr); `--with-worker`
// starts it too, for what only it does. (`--no-worker` is the default now and still accepted.)
const args = rest.filter((a) => a !== '--no-worker' && a !== '--with-worker');
if (rest.includes('--with-worker')) process.env.E2E_WITH_WORKER = '1';
if (mode === 'quick') {
  // Four browsers at once is quick but can starve a timing test, so what fails gets one run alone.
  const chromium = playwright('--project=chromium', '--workers=4', ...args);
  chromium.alone = playwright('--project=chromium', '--workers=1', '--last-failed', ...args);
  process.exitCode = (await stage('quick', [unit, chromium])) ? 0 : 1;
} else if (mode === 'full') {
  const unknown = args.filter((name) => !FULL[name]);
  if (unknown.length) {
    console.log(`No stage "${unknown.join(' ')}". Stages: ${Object.keys(FULL).join(' ')}`);
    process.exit(1);
  }
  let results = {};
  for (const name of args.length ? args : Object.keys(FULL)) {
    const ok = await stage(name, FULL[name]);
    if (!ok) process.exitCode = 1;
    results = record(name, ok);
  }
  const all = Object.keys(FULL);
  const passed = all.filter((name) => results[name]?.ok);
  const list = (names) => names.join(' ') || 'none';
  console.log(
    `full so far: ${passed.length}/${all.length} passed. ` +
      `Failed: ${list(all.filter((n) => results[n] && !results[n].ok))}. ` +
      `Not run: ${list(all.filter((n) => !results[n]))}.`,
  );
} else {
  console.log('Use: node scripts/test.mjs quick|full');
  process.exitCode = 1;
}
