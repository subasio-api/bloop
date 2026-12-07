// Starts the signaling Worker and the web app together. `node scripts/dev.mjs phone` serves HTTPS for phones.
// If a port is already taken (often a stale server from an earlier run), the next free one is used and printed,
// so the web app always talks to the Worker that was just started. Fails loudly if nothing is free.
import { spawn } from 'node:child_process';
import net from 'node:net';

/** True when something is listening on the port, on either IPv4 or IPv6 loopback. */
export function isBusy(port) {
  const tryHost = (host) =>
    new Promise((resolve) => {
      const s = net.connect({ port, host });
      s.once('connect', () => (s.destroy(), resolve(true)));
      s.once('error', () => resolve(false));
    });
  return Promise.all([tryHost('127.0.0.1'), tryHost('::1')]).then((r) => r.some(Boolean));
}

export async function freePort(start, tries = 20) {
  for (let p = start; p < start + tries; p++) if (!(await isBusy(p))) return p;
  throw new Error(
    `No free port between ${start} and ${start + tries - 1}. Close old dev servers and retry.`,
  );
}

async function main() {
  const phone = process.argv[2] === 'phone';
  const signalPort = await freePort(Number(process.env.SIGNAL_PORT ?? 8787));
  const webPort = await freePort(Number(process.env.WEB_PORT ?? 5173));
  if (signalPort !== 8787)
    console.log(`[dev] port 8787 is busy: signaling Worker on ${signalPort}`);
  if (webPort !== 5173) console.log(`[dev] port 5173 is busy: web app on ${webPort}`);
  const env = { ...process.env, SIGNAL_PORT: String(signalPort) };
  const run = (args) => spawn('npm', args, { stdio: 'inherit', shell: true, env });
  const procs = [
    run(['exec', '-w', 'signal', '--', 'wrangler', 'dev', '--port', String(signalPort)]),
    run([
      'run',
      'dev',
      '-w',
      'web',
      '--',
      '--port',
      String(webPort),
      '--strictPort',
      // Moved to another port: an older server is running, and Vite would refuse to start a second one.
      ...(webPort !== 5173 ? ['--bypass-lock'] : []),
      ...(phone ? ['--mode', 'phone'] : []),
    ]),
  ];
  const stop = () => procs.forEach((p) => p.kill());
  process.on('SIGINT', stop);
  procs.forEach((p) => p.on('exit', stop));
}

// Only start servers when run directly, not when imported by a test.
if (process.argv[1]?.endsWith('dev.mjs'))
  main().catch((e) => {
    console.error(`[dev] ${e.message}`);
    process.exit(1);
  });
