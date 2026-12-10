// Starts the web app and the local signaling it uses (a Nostr relay, a tracker and an iroh relay, the same
// ones the tests use) and the Cloudflare Worker, which is on its way out; `DEV_WORKER=0` leaves it out.
// The Worker stays on by default: over local Nostr a join request takes about 6 s to show in real
// browsers, and the human suite holds it to 3 s.
// `node scripts/dev.mjs phone` serves HTTPS for phones.
// If a port is already taken (often a stale server from an earlier run), the next free one is used and printed,
// so the web app always talks to the servers that were just started. Fails loudly if nothing is free.
// Ctrl+C ends all of them and everything they started.
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { freePort, isBusy } from './ports.mjs';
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

/** Says "Ready on" (as the Worker did) once the local relay and tracker answer. */
async function readyOn(nostrPort, trackerPort) {
  for (
    const end = Date.now() + 30_000;
    Date.now() < end;
    await new Promise((r) => setTimeout(r, 200))
  )
    if ((await isBusy(nostrPort)) && (await isBusy(trackerPort))) break;
  console.log(`[dev] Ready on local Nostr relay :${nostrPort} and tracker :${trackerPort}`);
}

async function main() {
  const phone = process.argv[2] === 'phone';
  await offerToStopOld({
    find: () => devProcesses(listProcesses()),
    ask: process.stdin.isTTY ? askInTerminal : undefined,
    kill: killTree,
    log: console.log,
  });
  const withWorker = process.env.DEV_WORKER !== '0';
  const signalPort = await freePort(Number(process.env.SIGNAL_PORT ?? 8787));
  const nostrPort = await freePort(Number(process.env.NOSTR_PORT ?? 7447));
  const trackerPort = await freePort(Number(process.env.TRACKER_PORT ?? 7448), 20, [nostrPort]);
  const irohPort = await freePort(Number(process.env.IROH_PORT ?? 7449), 20, [
    nostrPort,
    trackerPort,
  ]);
  const webPort = await freePort(Number(process.env.WEB_PORT ?? 5173));
  if (withWorker && signalPort !== 8787)
    console.log(`[dev] port 8787 is busy: signaling Worker on ${signalPort}`);
  if (webPort !== 5173) console.log(`[dev] port 5173 is busy: web app on ${webPort}`);
  const env = {
    ...process.env,
    SIGNAL_PORT: String(signalPort),
    // Pages reach the relay and tracker as /nostr and /tracker on their own origin (Vite proxies them).
    NOSTR_PORT: String(nostrPort),
    TRACKER_PORT: String(trackerPort),
    VITE_NOSTR_RELAYS: '/nostr',
    VITE_TRACKERS: '/tracker',
    // The iroh relay signs its own address in its handshake, so only pages on this PC use it.
    VITE_IROH_RELAYS: phone ? 'none' : `ws://127.0.0.1:${irohPort}`,
  };
  // Run by Node directly: no `npm` or `cmd` in between that could end and leave the server behind.
  const run = (workspace, tool, args) =>
    spawn(process.execPath, [join(ROOT, 'node_modules', tool), ...args], {
      cwd: join(ROOT, workspace),
      stdio: 'inherit',
      env,
      // Its own process group, so it can be ended with all it started (Windows uses taskkill instead).
      detached: process.platform !== 'win32',
    });
  const local = (command, args) =>
    spawn(command, args, {
      cwd: ROOT,
      stdio: 'inherit',
      env,
      detached: process.platform !== 'win32',
    });
  const procs = [
    ...(withWorker
      ? [run('signal', 'wrangler/bin/wrangler.js', ['dev', '--port', String(signalPort)])]
      : []),
    local(process.execPath, ['e2e/signalServers.ts', String(nostrPort), String(trackerPort)]),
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
  // The iroh relay is built with cargo, which takes a while the first time and may not be installed:
  // the others don't wait for it, and don't end with it.
  const iroh = phone
    ? undefined
    : local('cargo', [
        'run',
        '--quiet',
        '--example',
        'test_relay',
        '--manifest-path',
        'net/Cargo.toml',
        '--',
        String(irohPort),
      ]);
  iroh?.on('error', () =>
    console.log('[dev] no iroh relay (cargo not found): relay frames use the Worker only'),
  );
  let stopping = false;
  /** Either server ending, or the terminal asking us to, ends everything. */
  const stop = (code) => {
    if (stopping) return;
    stopping = true;
    for (const p of [...procs, iroh]) if (p?.pid) killTree(p.pid);
    process.exit(code);
  };
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP', 'SIGBREAK'])
    process.on(signal, () => stop(0));
  for (const p of procs) p.on('exit', (code) => stop(code ?? 1));
  if (!withWorker) await readyOn(nostrPort, trackerPort);
}

// Only start servers when run directly, not when imported by a test.
if (process.argv[1]?.endsWith('dev.mjs'))
  main().catch((e) => {
    console.error(`[dev] ${e.message}`);
    process.exit(1);
  });
