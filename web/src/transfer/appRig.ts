/**
 * Test rig: two desktop apps joined by a pretend room connection, driving the real `Sender` and
 * `Receiver`. Each app's Rust side is a fake that offers picked paths, fetches by ticket into
 * Downloads (optionally held mid-way) and reports as `native-transfer` events do. Only tests use it.
 */
import { vi } from 'vitest';
import type { FileOffer } from '../lib/transfer.ts';
import type { NativeEvent, NativeTransfers } from '../platform/nativeTransfer.ts';
import type { Ctrl } from '../transport/ctrl.ts';
import { FileWaits } from '../transport/fileWaits.ts';
import type { Peer } from '../transport/peer.ts';
import { onTransferMsg } from './control.ts';
import type { NativeFile } from './outgoing.ts';
import { Receiver } from './receiver.ts';
import { Sender } from './sender.ts';

export const SENDER = 'k-sending-app';
export const RECEIVER = 'k-receiving-app';
export const DOWNLOADS = 'C:/Users/me/Downloads';

/** Both apps' Rust sides: offers by ticket, what each fetch saved, what is held mid-way. */
export function apps() {
  const disk = new Map<string, Uint8Array>();
  const offers = new Map<string, { id: string; path: string }>();
  let n = 0;
  const app = (opts: { hold?: boolean } = {}) => {
    const handlers = new Set<(e: NativeEvent) => void>();
    const emit = (e: NativeEvent) => handlers.forEach((h) => h(e));
    const saved = new Map<string, Uint8Array>();
    /** Receives under way, held until `finish` (with `hold`). */
    const held = new Map<string, () => void>();
    const api = {
      saved,
      held,
      finishOne: () => {
        const [id, finish] = [...held][0];
        held.delete(id);
        finish();
      },
      offer: vi.fn(async (paths: string[]) => {
        const id = `send-${++n}`;
        offers.set(`ticket-${n}`, { id, path: paths[0] });
        return { id, ticket: `ticket-${n}`, files: 1, folders: 0, bytes: disk.get(paths[0])!.length };
      }),
      // Only an offer nobody has come for can be taken back.
      withdraw: vi.fn(async (id: string) => {
        const t = [...offers].find(([, o]) => o.id === id)?.[0];
        return t !== undefined && offers.delete(t);
      }),
      accept: vi.fn(async (ticket: string) => {
        const id = `receive-${++n}`;
        const o = offers.get(ticket);
        const total = o ? disk.get(o.path)!.length : 0;
        const event = (state: NativeEvent['state'], done: number, extra: Partial<NativeEvent> = {}) =>
          emit({ id, direction: 'receive', state, done, total, files: 1, error: null, saved: [], ...extra });
        setTimeout(() => {
          if (!o) return event('failed', 0, { error: 'the sender has no such offer any more' });
          offers.delete(ticket);
          event('active', 0);
          const finish = () => {
            const where = `${DOWNLOADS}/${o.path}`;
            saved.set(where, disk.get(o.path)!);
            event('done', total, { saved: [where] });
          };
          if (opts.hold) held.set(id, finish);
          else finish();
        });
        return id;
      }),
      pause: vi.fn(async () => true),
      resume: vi.fn(async () => true),
      cancel: vi.fn(async (id: string) => {
        if (held.delete(id)) {
          setTimeout(() => emit({ id, direction: 'receive', state: 'cancelled', done: 0, total: 0, files: 1, error: null, saved: [] }));
          return true;
        }
        return api.withdraw(id);
      }),
      list: vi.fn(async () => []),
      hash: vi.fn(async (path: string) => `hash-of-${path}`),
      read: vi.fn(async (path: string, offset: number, len: number) => disk.get(path)!.slice(offset, offset + len)),
      listen: async (h: (e: NativeEvent) => void) => {
        handlers.add(h);
        return () => void handlers.delete(h);
      },
    };
    return api satisfies NativeTransfers;
  };
  /** A file the person picked in the sending app. */
  const pick = (path: string, size: number): NativeFile => {
    disk.set(path, Uint8Array.from({ length: size }, (_, i) => i % 251));
    return { path, name: path, size, type: '' };
  };
  return { app, pick, offers, disk };
}

type App = ReturnType<ReturnType<typeof apps>['app']>;
export type FakePeer = Peer & { offers: FileOffer[]; sent: Ctrl[] };

let salts = 0;
/** One end of a room connection to `key`; `deliver` carries what it sends to the other end. */
function end(key: string, deliver: (m: Ctrl) => void): FakePeer {
  const p = {
    device: { key, name: key, kind: 'windows' },
    iroh: true,
    closed: false,
    link: { epoch: 0, data: undefined, sendData: vi.fn() },
    waits: new FileWaits(new Set()),
    offers: [] as FileOffer[],
    sent: [] as Ctrl[],
    send(m: Ctrl) {
      if (p.closed) return;
      p.sent.push(m);
      setTimeout(() => p.closed || deliver(m));
    },
    offer(o: FileOffer) {
      p.waits.forget(o.id);
      p.offers.push(o);
      p.send(o);
    },
    startSend: async (o: FileOffer) => ({ ...o, ks: `ks-${++salts}` }),
    startReceive: async () => new Uint8Array(4),
    inbound: { drop: () => {}, stillToCome: () => 0, add: () => ({}), clear: () => {} },
    flushWrites: async () => {},
    chunkSize: () => 1024,
    drained: async () => {},
    close() {
      p.closed = true;
      p.waits.close();
    },
  };
  return p as unknown as FakePeer;
}

/**
 * The sending app's `Sender` and the receiving app's `Receiver`, each talking to the other through
 * the current connection (none until `connect`). `drop` closes it, as a lost connection does.
 */
export function rig(from: App, to: App) {
  let link: { toReceiver: FakePeer; toSender: FakePeer } | undefined;
  const sender = new Sender((k) => (k === RECEIVER && link ? link.toReceiver : undefined), from);
  const receiver = new Receiver(
    { myKey: () => RECEIVER, peerFor: (k) => (k === SENDER && link ? link.toSender : undefined) },
    to,
  );
  return {
    sender,
    receiver,
    connect() {
      const toReceiver: FakePeer = end(RECEIVER, (m) => void onTransferMsg(toSender, m, sender, receiver));
      const toSender: FakePeer = end(SENDER, (m) => void onTransferMsg(toReceiver, m, sender, receiver));
      link = { toReceiver, toSender };
      sender.pump(RECEIVER);
      return link;
    },
    drop() {
      link?.toReceiver.close();
      link?.toSender.close();
      link = undefined;
    },
  };
}

/** Waits (up to a second) for `check` to hold. */
export async function until(check: () => boolean) {
  for (let i = 0; i < 200 && !check(); i++) await new Promise((r) => setTimeout(r, 5));
  if (!check()) throw new Error(`never happened: ${check}`);
}
