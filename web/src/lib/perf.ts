// Timing marks: how long the page takes to show a room, to connect to a device, and to move a file.
// Logged in dev, and readable in tests through `window.__bloopPerf`.
export type PerfTimings = {
  /** ms from page load until the room screen was shown. */
  roomShown?: number;
  /** ms from joining the room until the first device was fully connected. */
  joinToConnected?: number;
  /** Last finished transfer, in MB per second. */
  throughputMBs?: number;
};

const timings: PerfTimings = {};
let joinStart: number | undefined;

if (typeof window !== 'undefined') (window as unknown as { __bloopPerf: PerfTimings }).__bloopPerf = timings;

function record<K extends keyof PerfTimings>(key: K, value: number) {
  timings[key] = Math.round(value * 10) / 10;
  if (import.meta.env.DEV) console.info(`[bloop perf] ${key}: ${timings[key]}`);
}

export const perf = {
  roomShown() {
    if (timings.roomShown === undefined) record('roomShown', performance.now());
  },
  joinStart() {
    joinStart = performance.now();
    delete timings.joinToConnected;
  },
  connected() {
    if (joinStart !== undefined && timings.joinToConnected === undefined)
      record('joinToConnected', performance.now() - joinStart);
  },
  transfer(bytes: number, ms: number) {
    if (bytes > 0 && ms > 0) record('throughputMBs', bytes / 1e6 / (ms / 1000));
  },
};
