/** The 5 MB of random bytes the self-test sends, and its arrival: stored and hashed like any file. */
import { hashFile, storage } from '../lib/storage.ts';
import { Incoming, chunks, type FileOffer } from '../lib/transfer.ts';

export const TEST_BYTES = 5 * 1024 * 1024;

export async function makeTestFile() {
  const bytes = new Uint8Array(TEST_BYTES);
  for (let at = 0; at < bytes.length; at += 65_536)
    crypto.getRandomValues(bytes.subarray(at, at + 65_536));
  const blob = new Blob([bytes]);
  const offer: FileOffer = {
    t: 'file',
    id: crypto.randomUUID(),
    name: 'bloop self-test',
    size: blob.size,
    mime: '',
    hash: await hashFile(blob),
  };
  return { blob, offer };
}

export type TestFile = Awaited<ReturnType<typeof makeTestFile>>;

/** Sends the file through `put` and resolves once the other end has stored it and the hash matches. */
export async function transferTest(
  file: TestFile,
  chunk: number,
  /** Called with the receiving side; returns how to send one chunk. */
  link: (receive: (bytes: Uint8Array) => void) => (bytes: Uint8Array) => Promise<void>,
) {
  const incoming = new Incoming(file.offer, storage, `selftest-${crypto.randomUUID()}`);
  try {
    await incoming.start();
    let writes: Promise<unknown> = Promise.resolve();
    let failed: (e: unknown) => void;
    let stored: () => void;
    const arrived = new Promise<void>((resolve, reject) => {
      stored = resolve;
      failed = reject;
    });
    arrived.catch(() => {});
    const send = link((bytes) => {
      writes = writes
        .then(async () => {
          const r = await incoming.push(bytes);
          if (r === 'done') stored();
          if (r === 'bad') failed(new Error('The file arrived damaged.'));
        })
        .catch(failed);
    });
    for await (const c of chunks(file.blob, 0, chunk)) await Promise.race([send(c), arrived]);
    await arrived;
  } finally {
    await storage.remove(incoming.store).catch(() => {});
  }
}

/** "5 MB arrived intact in 1.2 s (4.2 MB/s)." */
export function speed(ms: number): string {
  const mb = TEST_BYTES / 1024 / 1024;
  const seconds = Math.max(ms, 1) / 1000;
  return `${mb} MB arrived intact in ${seconds.toFixed(1)} s (${(mb / seconds).toFixed(1)} MB/s).`;
}

/** Holds the sender back while the channel is still emptying. */
export async function drain(buffered: () => number) {
  while (buffered() > 4 * 1024 * 1024) await new Promise((r) => setTimeout(r, 20));
}
