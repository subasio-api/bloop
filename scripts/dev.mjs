// Starts the signaling Worker and the web app together. `node scripts/dev.mjs phone` serves HTTPS for phones.
// If a port is already taken (often a stale server from an earlier run), the next free one is used and printed,
// so the web app always talks to the Worker that was just started. Fails loudly if nothing is free.
// Ctrl+C ends both servers and everything they started.
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { freePort } from './ports.mjs';
import { ROOT, devProcesses, killTree, listProcesses } from './procs.mjs';

/**
 * Another bloop dev server is already running: say so, and offer to stop it if someone can answer
 * (`ask` is left out when there is no terminal to type into).
 */
export async function offerToStopOld({ find, ask, kill, log }) {
  let old;
  try {
    old = find();
  } catch {
    return; // Only a courtesy: starting must not depend on it.
  }
  if (!old.length) return;
  log('[dev] An older bloop dev server is still running.');
  if (!ask) return log('[dev] To stop it: npm run stop');
  if (/^n/i.test((await ask('[dev] Stop it first? [Y/n] ')).trim())) return;
  for (const p of old) kill(p.pid);
  // Its ports take a moment to come free.
  await new Promise((r) => setTimeout(r, 500));
}

async function askInTerminal(question) {
  const prompt = createInterface({ input: process.stdin, output: process.stdout });
  prompt.on('SIGINT', () => process.exit(130));
  const answer = await prompt.question(question);
  prompt.close();
  return answer;
}

async function main() {
  const phone = process.argv[2] === 'phone';
  await offerToStopOld({
    find: () => devProcesses(listProcesses()),
    ask: process.stdin.isTTY ? askInTerminal : undefined,
    kill: killTree,
    log: console.log,
  });
  const signalPort = await freePort(Number(process.env.SIGNAL_PORT ?? 8787));
  const webPort = await freePort(Number(process.env.WEB_PORT ?? 5173));
  if (signalPort !== 8787)
    console.log(`[dev] port 8787 is busy: signaling Worker on ${signalPort}`);
  if (webPort !== 5173) console.log(`[dev] port 5173 is busy: web app on ${webPort}`);
  const env = { ...process.env, SIGNAL_PORT: String(signalPort) };
  // Run by Node directly: no `npm` or `cmd` in between that could end and leave the server behind.
  const run = (workspace, tool, args) =>
    spawn(process.execPath, [join(ROOT, 'node_modules', tool), ...args], {
      cwd: join(ROOT, workspace),
      stdio: 'inherit',
      env,
      // Its own process group, so it can be ended with all it started (Windows uses taskkill instead).
      detached: process.platform !== 'win32',
    });
  const procs = [
    run('signal', 'wrangler/bin/wrangler.js', ['dev', '--port', String(signalPort)]),
    run('web', 'vite/bin/vite.js', [
      '--host',
      '--port',
      String(webPort),
      '--strictPort',
      // Moved to another port: an older server is running, and Vite would refuse to start a second one.
      ...(webPort !== 5173 ? ['--bypass-lock'] : []),
      ...(phone ? ['--mode', 'phone'] : []),
    ]),
  ];
  let stopping = false;
  /** Either server ending, or the terminal asking us to, ends everything. */
  const stop = (code) => {
    if (stopping) return;
    stopping = true;
    for (const p of procs) killTree(p.pid);
    process.exit(code);
  };
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP', 'SIGBREAK'])
    process.on(signal, () => stop(0));
  for (const p of procs) p.on('exit', (code) => stop(code ?? 1));
}

// Only start servers when run directly, not when imported by a test.
if (process.argv[1]?.endsWith('dev.mjs'))
  main().catch((e) => {
    console.error(`[dev] ${e.message}`);
    process.exit(1);
  });
