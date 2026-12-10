// Which local ports are taken.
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

/** The first free port from `start`, none of `avoid` (ports chosen but not listening yet). */
export async function freePort(start, tries = 20, avoid = []) {
  for (let p = start; p < start + tries; p++)
    if (!avoid.includes(p) && !(await isBusy(p))) return p;
  throw new Error(
    `No free port between ${start} and ${start + tries - 1}. Run "npm run stop" and retry.`,
  );
}
