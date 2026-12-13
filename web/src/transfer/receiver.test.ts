import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileOffer } from '../lib/transfer.ts';
import type { NativeEvent, NativeTransfers } from '../platform/nativeTransfer.ts';
import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';

// The storage worker, sounds, confetti and alerts are not what is checked here.
vi.mock('../lib/storage.ts', () => ({
  storage: { quota: async () => null, remove: async () => {} },
  sealedStorage: { size: async () => 0, write: async () => {}, hash: async () => '', remove: async () => {} },
}));
vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../lib/confetti.ts', () => ({ celebrate: () => {} }));
vi.mock('../room/alert.ts', () => ({ alertMe: () => {} }));
// My people, as the accept rules read it: key -> saved contact.
const saved = vi.hoisted(() => new Map<string, object>());
vi.mock('../lib/contacts.ts', () => ({ getContact: async (key: string) => saved.get(key) }));

const { Receiver } = await import('./receiver.ts');
const { useBloop } = await import('../store.ts');

/** A connected device as the receiver sees it: what it was sent, and its file waits. */
function peer(key = 'k-sender') {
  const sent: Ctrl[] = [];
  const p = {
    device: { key, name: 'PC', kind: 'windows' },
    closed: false,
    sent,
    send: (m: Ctrl) => void sent.push(m),
    inbound: { drop: () => {}, stillToCome: () => 0, add: () => ({}) },
    flushWrites: async () => {},
    startReceive: async () => new Uint8Array(4),
  };
  return p as unknown as Peer & { sent: Ctrl[] };
}

/** The receiving app's Rust side: `fetch` decides what its events say. */
function app(fetch: 'saves' | 'fails' | 'hangs') {
  let handler: (e: NativeEvent) => void = () => {};
  const event = (state: NativeEvent['state'], extra: Partial<NativeEvent> = {}) =>
    handler({ id: 'receive-1', direction: 'receive', state, done: 0, total: 5, files: 1, error: null, saved: [], ...extra });
  const api = {
    accept: vi.fn(async () => {
      setTimeout(() => {
        if (fetch === 'saves') {
          event('active', { done: 2 });
          event('done', { done: 5, saved: ['C:/Users/me/Downloads/a.txt'] });
        } else if (fetch === 'fails') event('failed', { error: 'no route' });
        else event('active', { done: 1 });
      });
      return 'receive-1';
    }),
    pause: vi.fn(async () => true),
    resume: vi.fn(async () => true),
    // As the app does: the receive ends as cancelled.
    cancel: vi.fn(async () => {
      setTimeout(() => event('cancelled'));
      return true;
    }),
    listen: async (h: (e: NativeEvent) => void) => {
      handler = h;
      return () => {};
    },
  };
  return api as unknown as NativeTransfers & Pick<typeof api, 'accept' | 'pause' | 'resume' | 'cancel'>;
}

const offer = (extra: Partial<FileOffer> = {}): FileOffer => ({
  t: 'file',
  id: 'f1',
  name: 'a.txt',
  size: 5,
  mime: 'text/plain',
  hash: 'h',
  ks: 'AAAAAAAAAAAAAAAAAAAAAA==',
  ...extra,
});

const host = (p: Peer) => ({ myKey: () => 'k-me', peerFor: () => p });
const until = async (check: () => boolean) => {
  for (let i = 0; i < 200 && !check(); i++) await new Promise((r) => setTimeout(r, 5));
  expect(check()).toBe(true);
};
const item = () => useBloop.getState().inbox.find((i) => i.id === 'f1')?.file;

beforeEach(() => {
  useBloop.setState({ inbox: [], transferErrors: [], askFirst: false });
  saved.clear();
  vi.spyOn(console, 'info').mockImplementation(() => {});
});

describe('Receiver: accept rules', () => {
  const fresh = () => {
    // As a new device starts: "Ask me before receiving files" on, nobody verified.
    const { askFirst, autoAcceptVerified, verified, keyChanged } = useBloop.getInitialState();
    useBloop.setState({ askFirst, autoAcceptVerified, verified, keyChanged });
  };

  it('asks about a file from someone who is not your linked device, saved or not', async () => {
    fresh();
    saved.set('k-room', { source: 'room' });
    for (const key of ['k-stranger', 'k-room']) {
      useBloop.setState({ inbox: [] });
      const p = peer(key);
      await new Receiver(host(p), null).offer(p, offer());
      expect(item()?.status).toBe('offered');
      expect(p.sent).toEqual([]);
    }
  });

  it('takes files from your own linked device and from someone you always accept from at once', async () => {
    fresh();
    saved.set('k-linked', { source: 'linked' });
    saved.set('k-always', { source: 'room', alwaysAccept: true });
    for (const key of ['k-linked', 'k-always']) {
      useBloop.setState({ inbox: [] });
      const p = peer(key);
      await new Receiver(host(p), null).offer(p, offer());
      expect(item()?.status).toBe('receiving');
      expect(p.sent).toEqual([{ t: 'accept', id: 'f1', offset: 0, ks: offer().ks }]);
    }
  });

  it('asks about an original behind a preview even from your linked device or with asking off', async () => {
    fresh();
    saved.set('k-linked', { source: 'linked' });
    for (const [key, askFirst] of [['k-linked', true], ['k-stranger', false]] as const) {
      useBloop.setState({ inbox: [], askFirst });
      const p = peer(key);
      await new Receiver(host(p), null).offer(p, { ...offer(), hold: true });
      expect(item()?.status).toBe('offered');
      expect(p.sent).toEqual([]);
    }
  });

  it('answers a Drop bundle as one: Accept all takes its files and its later ones, Decline refuses them (H2)', async () => {
    fresh();
    const p = peer('k-stranger');
    const receiver = new Receiver(host(p), null);
    const drop = (id: string, bundleId: string) => offer({ id, name: `${id}.txt`, bundleId, count: 4 });
    const statusOf = (id: string) => useBloop.getState().inbox.find((i) => i.id === id)?.file?.status;

    await receiver.offer(p, drop('a1', 'd1'));
    await receiver.offer(p, drop('a2', 'd1'));
    await receiver.offer(p, drop('b1', 'd2'));
    expect(useBloop.getState().inbox.find((i) => i.id === 'a1')?.file?.bundle).toEqual({ id: 'd1', count: 4 });
    receiver.answerBundle('k-stranger', 'd1', true);
    await until(() => statusOf('a1') === 'receiving' && statusOf('a2') === 'receiving');
    expect(statusOf('b1')).toBe('offered'); // another drop is still asked about
    await receiver.offer(p, drop('a3', 'd1')); // a later file of the accepted drop: taken at once
    expect(statusOf('a3')).toBe('receiving');

    receiver.answerBundle('k-stranger', 'd2', false);
    expect(statusOf('b1')).toBeUndefined();
    p.sent.length = 0;
    await receiver.offer(p, drop('b2', 'd2')); // a later file of the declined drop: refused, never shown
    expect(statusOf('b2')).toBeUndefined();
    expect(p.sent).toEqual([{ t: 'bad', id: 'b2', reason: 'cancelled' }]);

    // Another device can't ride on this drop's answer.
    const other = peer('k-other');
    await receiver.offer(other, offer({ id: 'c1', bundleId: 'd1', count: 4 }));
    expect(statusOf('c1')).toBe('offered');
  });
});

describe('Receiver: app to app', () => {
  it('fetches over iroh, reports progress, "ok" and the "saved" receipt, and never asks for chunks', async () => {
    const p = peer();
    const native = app('saves');
    await new Receiver(host(p), native).offer(p, offer({ ticket: 'T' }));
    await until(() => item()?.status === 'done');
    expect(native.accept).toHaveBeenCalledWith('T', undefined);
    expect(item()).toMatchObject({ native: true, saved: 'C:/Users/me/Downloads/a.txt', received: 5, kept: true });
    // In Downloads already, so it is saved: the receipt follows the "ok".
    expect(p.sent).toEqual([
      { t: 'prog', id: 'f1', bytes: 2 },
      { t: 'ok', id: 'f1' },
      { t: 'saved', id: 'f1' },
    ]);
  });

  it('with iroh blocked, takes it the old way, answering the latest offer, with no error', async () => {
    const p = peer();
    const receiver = new Receiver(host(p), app('fails'));
    await receiver.offer(p, offer({ ticket: 'T1', ks: 'first' }));
    // The route changed meanwhile and the sender offered it again with a new key.
    await receiver.offer(p, offer({ ticket: 'T2', ks: 'second' }));
    await until(() => p.sent.some((m) => m.t === 'accept'));
    expect(p.sent).toEqual([{ t: 'accept', id: 'f1', offset: 0, ks: 'second' }]);
    expect(item()).toMatchObject({ status: 'receiving', received: 0 });
    expect(item()?.native).toBeUndefined();
    expect(useBloop.getState().transferErrors).toEqual([]);
  });

  it('asks first before fetching anything', async () => {
    useBloop.setState({ askFirst: true, autoAcceptVerified: false });
    const p = peer();
    const native = app('saves');
    const receiver = new Receiver(host(p), native);
    await receiver.offer(p, offer({ ticket: 'T' }));
    expect(item()?.status).toBe('offered');
    expect(native.accept).not.toHaveBeenCalled();
    receiver.acceptOffer('f1');
    await until(() => item()?.status === 'done');
    expect(native.accept).toHaveBeenCalledOnce();
  });
});

describe('Receiver: pause, resume and cancel app to app', () => {
  it('pause and resume go to the app, which keeps what arrived', async () => {
    const p = peer();
    const native = app('hangs');
    const receiver = new Receiver(host(p), native);
    await receiver.offer(p, offer({ ticket: 'T' }));
    await until(() => item()?.received === 1);
    receiver.setPaused('f1', true);
    expect(native.pause).toHaveBeenCalledWith('receive-1');
    expect(item()?.paused).toBe(true);
    receiver.setPaused('f1', false);
    expect(native.resume).toHaveBeenCalledWith('receive-1');
    expect(p.sent).toContainEqual({ t: 'pause', id: 'f1', on: true });
  });

  it('the receiver’s Cancel stops the app, tells the sender, and never goes the old way', async () => {
    const p = peer();
    const native = app('hangs');
    const receiver = new Receiver(host(p), native);
    await receiver.offer(p, offer({ ticket: 'T' }));
    await until(() => item()?.received === 1);
    receiver.cancel('f1');
    expect(native.cancel).toHaveBeenCalledWith('receive-1');
    expect(item()).toBeUndefined();
    await new Promise((r) => setTimeout(r, 20));
    expect(p.sent.filter((m) => m.t !== 'prog')).toEqual([{ t: 'bad', id: 'f1', reason: 'cancelled' }]);
    expect(item()).toBeUndefined();
  });

  it('the sender’s Cancel stops the app too', async () => {
    const p = peer();
    const native = app('hangs');
    const receiver = new Receiver(host(p), native);
    await receiver.offer(p, offer({ ticket: 'T' }));
    await until(() => item()?.received === 1);
    receiver.aborted(p, 'f1');
    expect(native.cancel).toHaveBeenCalledWith('receive-1');
    await new Promise((r) => setTimeout(r, 20));
    expect(p.sent.some((m) => m.t === 'accept')).toBe(false);
    expect(item()).toBeUndefined();
  });
});

/**
 * An offer goes to every device it is sent to with the same id, so another device in the room
 * knows it. Only the device that offered a file may change, cancel or fail it.
 */
describe('Receiver: another device reusing an offer id', () => {
  const sender = () => peer('k-alex');
  const other = () => peer('k-eve');
  const inbox = () => useBloop.getState().inbox;

  it('cannot put its own file in place of an offer waiting for Accept', async () => {
    useBloop.setState({ askFirst: true, autoAcceptVerified: false });
    const [alex, eve] = [sender(), other()];
    const receiver = new Receiver({ myKey: () => 'k-me', peerFor: (k) => (k === 'k-alex' ? alex : eve) }, null);
    await receiver.offer(alex, offer({ name: 'plan.pdf' }));
    await receiver.offer(eve, offer({ name: 'plan.pdf.exe', size: 9 }));
    expect(inbox()).toHaveLength(1);
    expect(inbox()[0]).toMatchObject({ from: 'k-alex', file: { name: 'plan.pdf', size: 5, status: 'offered' } });
    receiver.acceptOffer('f1');
    await until(() => alex.sent.some((m) => m.t === 'accept'));
    expect(eve.sent).toEqual([]);
  });

  it('cannot take over a file that is arriving', async () => {
    const [alex, eve] = [sender(), other()];
    const receiver = new Receiver({ myKey: () => 'k-me', peerFor: (k) => (k === 'k-alex' ? alex : eve) }, null);
    await receiver.offer(alex, offer());
    await receiver.offer(eve, offer({ name: 'other.exe' }));
    expect(inbox()).toHaveLength(1);
    expect(inbox()[0]).toMatchObject({ from: 'k-alex', file: { name: 'a.txt', status: 'receiving' } });
    expect(eve.sent).toEqual([]);
  });

  it('cannot cancel or fail it', async () => {
    const [alex, eve] = [sender(), other()];
    const receiver = new Receiver({ myKey: () => 'k-me', peerFor: (k) => (k === 'k-alex' ? alex : eve) }, null);
    await receiver.offer(alex, offer());
    receiver.aborted(eve, 'f1');
    receiver.noJob('k-eve', 'f1');
    expect(item()).toMatchObject({ status: 'receiving' });
    expect(useBloop.getState().transferErrors).toEqual([]);
    receiver.aborted(alex, 'f1');
    expect(item()).toBeUndefined();
  });
});

describe('Receiver: browser or no ticket', () => {
  it('a browser ignores a ticket and accepts the old way', async () => {
    const p = peer();
    await new Receiver(host(p), null).offer(p, offer({ ticket: 'T' }));
    expect(p.sent).toEqual([{ t: 'accept', id: 'f1', offset: 0, ks: 'AAAAAAAAAAAAAAAAAAAAAA==' }]);
  });

  it('the app takes an offer without a ticket (from a browser) the old way', async () => {
    const p = peer();
    const native = app('saves');
    await new Receiver(host(p), native).offer(p, offer());
    expect(native.accept).not.toHaveBeenCalled();
    expect(p.sent[0]).toMatchObject({ t: 'accept', id: 'f1' });
  });
});
