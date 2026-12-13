import { afterEach, describe, expect, it, vi } from 'vitest';
import type { NativeEvent, NativeTransfers } from '../platform/nativeTransfer.ts';
import { canFetch, offerIroh, receiveIroh, withdrawIroh } from './iroh.ts';
import { hashNative, nativeFiles, readChunks, type NativeFile, type Outgoing } from './outgoing.ts';

/** Bytes of a picked file, by path, as the app's Rust side would read them from disk. */
const disk = new Map<string, Uint8Array>();
const bytes = (n: number) => Uint8Array.from({ length: n }, (_, i) => (i * 7) % 251);

/**
 * Two desktop apps (or one) sharing a pretend network: an offer made on one can be fetched by the
 * other with its ticket, unless iroh is blocked, in which case the fetch fails as it would in Rust.
 */
function network(opts: { blocked?: boolean; silent?: boolean; offerFails?: boolean } = {}) {
  const offers = new Map<string, string>();
  let next = 0;
  const app = () => {
    const handlers = new Set<(e: NativeEvent) => void>();
    const saved = new Map<string, Uint8Array>();
    const emit = (e: NativeEvent) => handlers.forEach((h) => h(e));
    const api = {
      saved,
      emit,
      offer: vi.fn(async (...[paths]: [paths: string[], contact?: string]) => {
        if (opts.offerFails) throw new Error('could not bind a UDP socket');
        const id = `send-${++next}`;
        offers.set(`ticket-${id}`, paths[0]);
        return { id, ticket: `ticket-${id}`, files: 1, folders: 0, bytes: disk.get(paths[0])!.length };
      }),
      withdraw: vi.fn(async (id: string) => offers.delete(`ticket-${id}`)),
      accept: vi.fn(async (...[ticket]: [ticket: string, contact?: string]) => {
        const id = `receive-${++next}`;
        const path = offers.get(ticket);
        const total = path ? disk.get(path)!.length : 0;
        const event = (state: NativeEvent['state'], done: number, extra: Partial<NativeEvent> = {}) =>
          emit({ id, direction: 'receive', state, done, total, files: 1, error: null, saved: [], ...extra });
        // Events come on their own time, sometimes before `accept` has even returned.
        queueMicrotask(() => {
          if (opts.silent) return;
          if (opts.blocked || !path) return event('failed', 0, { error: 'no route to the other app' });
          offers.delete(ticket);
          event('active', total / 2);
          saved.set(`Downloads/${path}`, disk.get(path)!);
          event('done', total, { saved: [`Downloads/${path}`] });
        });
        return id;
      }),
      pause: vi.fn(async () => true),
      resume: vi.fn(async () => true),
      cancel: vi.fn(async () => true),
      list: vi.fn(async () => []),
      hash: vi.fn(async (path: string) => `hash-of-${path}`),
      read: vi.fn(async (path: string, offset: number, len: number) =>
        disk.get(path)!.slice(offset, offset + len),
      ),
      listen: vi.fn(async (h: (e: NativeEvent) => void) => {
        handlers.add(h);
        return () => void handlers.delete(h);
      }),
    };
    return api satisfies NativeTransfers;
  };
  return { app, offers };
}

const quiet = { progress: () => {} };

const picked = (path: string, n: number): NativeFile => {
  disk.set(path, bytes(n));
  return { path, name: path, size: n, type: '' };
};

async function collect(f: Outgoing, from: number, size: number, api: NativeTransfers | null) {
  const out: number[] = [];
  for await (const piece of readChunks(f, from, size, api)) out.push(...piece);
  return Uint8Array.from(out);
}

/**
 * One file from one device to another, as `Sender.sendOne` and `Receiver.begin` decide it: the
 * iroh ticket goes only from an app to an app; the receiving app fetches it, and anything that
 * goes wrong there sends it the old way (read here as the old path would, chunk by chunk).
 */
async function deliver(file: Outgoing, from: NativeTransfers | null, to: NativeTransfers | null) {
  const errors: string[] = [];
  const peerHasIroh = to !== null;
  const via = await offerIroh(from, file, peerHasIroh).catch((e) => void errors.push(String(e)));
  const ticket = via ? via.ticket : undefined;
  if (canFetch(to, ticket)) {
    const r = await receiveIroh(to!, ticket!, quiet, 50);
    if ('saved' in r) return { how: 'iroh' as const, via, errors };
  }
  // The old way: the receiver accepts in the room's channel, and the sender withdraws its ticket.
  withdrawIroh(from, via ?? undefined);
  const got = await collect(file, 0, 1000, from);
  return { how: 'old' as const, via, got, errors };
}

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('which way a file goes', () => {
  it('app to app: over iroh, saved by the receiving app, never read in the webview', async () => {
    const net = network();
    const [a, b] = [net.app(), net.app()];
    const file = picked('report.pdf', 4321);
    const r = await deliver(file, a, b);
    expect(r.how).toBe('iroh');
    expect(b.saved.get('Downloads/report.pdf')).toEqual(disk.get('report.pdf'));
    expect(a.read).not.toHaveBeenCalled();
    expect(a.offer).toHaveBeenCalledWith(['report.pdf'], undefined);
    expect(net.offers.size).toBe(0);
  });

  it('app to browser: no ticket is made; the file is read from disk the old way', async () => {
    const net = network();
    const a = net.app();
    const file = picked('photo.jpg', 2500);
    const r = await deliver(file, a, null);
    expect(r.how).toBe('old');
    expect(a.offer).not.toHaveBeenCalled();
    expect(r.got).toEqual(disk.get('photo.jpg'));
    expect(a.read).toHaveBeenCalledTimes(3);
    expect(await hashNative(file, a)).toBe('hash-of-photo.jpg');
  });

  it('browser to app: a File has no path, so it goes the old way', async () => {
    const net = network();
    const b = net.app();
    const file = new File([bytes(1500)], 'notes.txt');
    const r = await deliver(file, null, b);
    expect(r.how).toBe('old');
    expect(r.got).toEqual(bytes(1500));
    expect(b.accept).not.toHaveBeenCalled();
  });

  it('browser to browser: unchanged', async () => {
    const file = new File([bytes(10)], 'a.bin');
    expect(await offerIroh(null, file, false)).toBeUndefined();
    expect(canFetch(null, 'ticket')).toBe(false);
    expect((await deliver(file, null, null)).got).toEqual(bytes(10));
  });

  it('a File from the app (pasted, say) still goes the old way to another app', async () => {
    const a = network().app();
    expect(await offerIroh(a, new File([bytes(3)], 'x'), true)).toBeUndefined();
    expect(a.offer).not.toHaveBeenCalled();
  });
});

describe('with iroh blocked the file arrives the old way, with no error', () => {
  it('the receiving app cannot reach the sender', async () => {
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    const net = network({ blocked: true });
    const [a, b] = [net.app(), net.app()];
    const file = picked('big.iso', 3000);
    const r = await deliver(file, a, b);
    expect(r.how).toBe('old');
    expect(r.got).toEqual(disk.get('big.iso'));
    expect(r.errors).toEqual([]);
    expect(b.saved.size).toBe(0);
    expect(a.withdraw).toHaveBeenCalled();
    expect(net.offers.size).toBe(0);
    info.mockRestore();
  });

  it('the sending app cannot start iroh at all', async () => {
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    const net = network({ offerFails: true });
    const [a, b] = [net.app(), net.app()];
    const file = picked('song.mp3', 1200);
    const r = await deliver(file, a, b);
    expect(r.how).toBe('old');
    expect(r.via).toBeUndefined();
    expect(r.got).toEqual(disk.get('song.mp3'));
    expect(r.errors).toEqual([]);
    expect(b.accept).not.toHaveBeenCalled();
    expect(info).toHaveBeenCalled();
  });

  it('nothing moves in time', async () => {
    const net = network({ silent: true });
    const [a, b] = [net.app(), net.app()];
    const r = await deliver(picked('slow.bin', 900), a, b);
    expect(r.how).toBe('old');
    expect(r.got).toEqual(disk.get('slow.bin'));
  });

  it('accept itself fails (a damaged ticket)', async () => {
    const b = network().app();
    b.accept.mockRejectedValueOnce('bad ticket');
    expect(await receiveIroh(b, 'junk', quiet, 1000)).toEqual({ fallback: 'bad ticket' });
  });
});

describe('receiveIroh', () => {
  it('reports progress and where the file was saved, ignoring other transfers', async () => {
    const net = network();
    const [a, b] = [net.app(), net.app()];
    const offer = (await offerIroh(a, picked('one.txt', 100), true))!;
    const progress = vi.fn();
    const started = vi.fn();
    const done = receiveIroh(b, offer.ticket, { progress, started });
    // Someone else's transfer and a send on this app are not this one.
    b.emit({ id: 'receive-x', direction: 'receive', state: 'failed', done: 0, total: 1, files: 1, error: 'x', saved: [] });
    expect(await done).toEqual({ saved: ['Downloads/one.txt'] });
    expect(progress).toHaveBeenCalledWith(50);
    expect(started).toHaveBeenCalledWith(expect.stringMatching(/^receive-/));
  });

  it('a pause is not a failure, even before anything moved; a cancel ends it', async () => {
    vi.useFakeTimers();
    const b = network().app();
    b.accept.mockImplementationOnce(async () => 'receive-p');
    const progress = vi.fn();
    const result = receiveIroh(b, 't', { progress }, 1000);
    await vi.advanceTimersByTimeAsync(10);
    const at = (state: NativeEvent['state'], done: number) =>
      b.emit({ id: 'receive-p', direction: 'receive', state, done, total: 9, files: 1, error: null, saved: [] });
    at('paused', 0);
    // Paused for longer than the start timer: still not taken the old way.
    await vi.advanceTimersByTimeAsync(5000);
    at('active', 4);
    at('cancelled', 4);
    expect(await result).toEqual({ cancelled: true });
    expect(progress).toHaveBeenLastCalledWith(4);
  });

  it('once moving, a slow transfer is not cut off by the start timer', async () => {
    vi.useFakeTimers();
    const b = network().app();
    let id = '';
    b.accept.mockImplementationOnce(async () => (id = 'receive-slow'));
    const result = receiveIroh(b, 't', quiet, 1000);
    await vi.advanceTimersByTimeAsync(10);
    b.emit({ id, direction: 'receive', state: 'active', done: 1, total: 9, files: 1, error: null, saved: [] });
    await vi.advanceTimersByTimeAsync(5000);
    b.emit({ id, direction: 'receive', state: 'done', done: 9, total: 9, files: 1, error: null, saved: ['D/f'] });
    expect(await result).toEqual({ saved: ['D/f'] });
  });

  it('stops listening once it has an answer', async () => {
    const net = network({ blocked: true });
    const b = net.app();
    const stop = vi.fn();
    b.listen.mockImplementationOnce(async () => stop);
    await receiveIroh(b, 'ticket-none', quiet, 1000);
    // `listen` was replaced, so nothing reports; the timer gives the answer and listening stops.
    expect(stop).toHaveBeenCalled();
  });
});

describe('your people (item 10)', () => {
  it('the contact goes to the app with the offer and the accept, so it applies their trust', async () => {
    const net = network();
    const [a, b] = [net.app(), net.app()];
    const offer = (await offerIroh(a, picked('c.txt', 10), true, 'bob-key'))!;
    expect(a.offer).toHaveBeenCalledWith(['c.txt'], 'bob-key');
    await receiveIroh(b, offer.ticket, { ...quiet, contact: 'alice-key' });
    expect(b.accept).toHaveBeenCalledWith(offer.ticket, 'alice-key');
  });

  it('an offer slow to come (Tor starting) goes the old way, and is taken back when it comes', async () => {
    vi.useFakeTimers();
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    const a = network().app();
    let ready: (o: { id: string; ticket: string; files: number; folders: number; bytes: number }) => void = () => {};
    a.offer.mockImplementationOnce(() => new Promise((r) => (ready = r)));
    const via = offerIroh(a, picked('t.txt', 10), true, 'carol-key', 1000);
    await vi.advanceTimersByTimeAsync(1000);
    expect(await via).toBeUndefined();
    ready({ id: 'send-late', ticket: 't', files: 1, folders: 0, bytes: 10 });
    await vi.advanceTimersByTimeAsync(0);
    expect(a.withdraw).toHaveBeenCalledWith('send-late');
    info.mockRestore();
  });
});

describe('picked files', () => {
  it('folders are left out until folder sending exists', () => {
    expect(
      nativeFiles([
        { path: '/a/x.txt', name: 'x.txt', size: 3, isDirectory: false },
        { path: '/a/Photos', name: 'Photos', size: 0, isDirectory: true },
      ]),
    ).toEqual([{ path: '/a/x.txt', name: 'x.txt', size: 3, type: '' }]);
  });

  it('reads from an offset in chunks, and an empty file gives nothing', async () => {
    const a = network().app();
    const f = picked('r.bin', 2050);
    expect(await collect(f, 1000, 512, a)).toEqual(disk.get('r.bin')!.slice(1000));
    expect(await collect(picked('empty', 0), 0, 512, a)).toEqual(new Uint8Array());
  });

  it('a file that got shorter after it was picked fails instead of hanging', async () => {
    const a = network().app();
    const f = picked('shrunk.bin', 100);
    disk.set('shrunk.bin', bytes(40));
    await expect(collect(f, 0, 64, a)).rejects.toThrow('shorter');
  });

  it('a path needs the app', async () => {
    await expect(collect(picked('p', 5), 0, 5, null)).rejects.toThrow('cannot read file paths');
  });

  it('withdrawing never throws', () => {
    const a = network().app();
    a.withdraw.mockRejectedValueOnce(new Error('gone'));
    expect(() => withdrawIroh(a, { id: 'x', ticket: 't', files: 1, folders: 0, bytes: 1 })).not.toThrow();
    withdrawIroh(a, undefined);
    withdrawIroh(null, { id: 'x', ticket: 't', files: 1, folders: 0, bytes: 1 });
    expect(a.withdraw).toHaveBeenCalledTimes(1);
  });
});
