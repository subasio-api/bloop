import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileOffer } from '../lib/transfer.ts';
import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';

// The storage worker, sounds, confetti, alerts and saved people are not what is checked here.
vi.mock('../lib/storage.ts', () => ({
  storage: { quota: async () => null, remove: async () => {} },
  sealedStorage: { size: async () => 0, write: async () => {}, hash: async () => '', remove: async () => {} },
}));
vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../lib/confetti.ts', () => ({ celebrate: () => {} }));
vi.mock('../room/alert.ts', () => ({ alertMe: () => {} }));
vi.mock('../room/approval.ts', () => ({ askedAbout: () => {} }));
vi.mock('../lib/contacts.ts', () => ({ getContact: async () => undefined }));

const { Receiver } = await import('./receiver.ts');
const { useBloop } = await import('../store.ts');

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
const item = () => useBloop.getState().inbox.find((i) => i.id === 'f1')?.file;

beforeEach(() => {
  useBloop.setState({ inbox: [], transferErrors: [], askFirst: true });
  vi.spyOn(console, 'warn').mockImplementation(() => {});
});

describe('Receiver: folders', () => {
  it.each(['../../Windows', '/etc', 'C:/Users', 'a\\..\\b', 'a/../b', ''])(
    'refuses a file whose folder is %j: no card, nothing stored, the sender told why',
    async (path) => {
      const p = peer();
      await new Receiver(host(p), null).offer(p, offer({ path, batch: 'b1' }));
      expect(item()).toBeUndefined();
      expect(p.sent).toEqual([{ t: 'bad', id: 'f1', reason: 'unsafe' }]);
    },
  );

  it('shows a file of a folder with its folder and batch', async () => {
    const p = peer();
    await new Receiver(host(p), null).offer(p, offer({ path: 'Trip/day 1', batch: 'b1' }));
    expect(item()).toMatchObject({ name: 'a.txt', folder: 'Trip/day 1', batch: 'b1', status: 'offered' });
  });

  it('ignores a batch that is not a short string', async () => {
    const p = peer();
    await new Receiver(host(p), null).offer(p, offer({ path: 'Trip', batch: 'x'.repeat(65) }));
    expect(item()?.batch).toBeUndefined();
    expect(item()?.folder).toBe('Trip');
  });
});

describe('Receiver: Accept or Decline for a whole folder', () => {
  const inTrip = (id: string, path = 'Trip') => offer({ id, path, batch: 'b1' });
  const status = (id: string) => useBloop.getState().inbox.find((i) => i.id === id)?.file?.status;

  it('accepts the files offered now and the later ones, and only that folder', async () => {
    const p = peer();
    const r = new Receiver(host(p), null);
    await r.offer(p, inTrip('f1'));
    await r.offer(p, inTrip('f2', 'Music'));
    r.answerFolder('k-sender', 'b1', 'Trip', true);
    await vi.waitFor(() => expect(status('f1')).toBe('receiving'));
    // Later files of Trip (at any depth) come in without asking; Music still waits.
    await r.offer(p, inTrip('f3', 'Trip/day 1'));
    expect(status('f3')).toBe('receiving');
    expect(status('f2')).toBe('offered');
    // The same folder name from another device, or another send, still asks.
    const other = peer('k-other');
    await r.offer(other, { ...inTrip('f4'), batch: 'b1' });
    await r.offer(p, { ...inTrip('f5'), batch: 'b2' });
    expect(status('f4')).toBe('offered');
    expect(status('f5')).toBe('offered');
  });

  it('declines the files offered now and the later ones, quietly', async () => {
    const p = peer();
    const r = new Receiver(host(p), null);
    await r.offer(p, inTrip('f1'));
    r.answerFolder('k-sender', 'b1', 'Trip', false);
    await r.offer(p, inTrip('f2', 'Trip/x'));
    expect(useBloop.getState().inbox).toEqual([]);
    expect(p.sent).toEqual([
      { t: 'bad', id: 'f1', reason: 'cancelled' },
      { t: 'bad', id: 'f2', reason: 'cancelled' },
    ]);
  });
});

describe('Receiver: rename for this transfer', () => {
  it('takes the new name from the device that offered it, and accepting uses it', async () => {
    const p = peer();
    const r = new Receiver(host(p), null);
    await r.offer(p, offer());
    r.renamed('k-sender', 'f1', '  holiday.txt ');
    expect(item()?.name).toBe('holiday.txt');
    r.acceptOffer('f1');
    await vi.waitFor(() => expect(item()?.status).toBe('receiving'));
    expect(item()?.name).toBe('holiday.txt');
  });

  it('ignores a rename from another device, an empty name, or once saved', async () => {
    const p = peer();
    const r = new Receiver(host(p), null);
    await r.offer(p, offer());
    r.renamed('k-other', 'f1', 'evil.txt');
    r.renamed('k-sender', 'f1', '   ');
    r.renamed('k-sender', 'f1', 42);
    expect(item()?.name).toBe('a.txt');
    r.kept('f1');
    r.renamed('k-sender', 'f1', 'late.txt');
    expect(item()?.name).toBe('a.txt');
  });
});

describe('Receiver: "Saved" receipts', () => {
  it('tells the sender once when the person saved it', async () => {
    const p = peer();
    const r = new Receiver(host(p), null);
    await r.offer(p, offer());
    r.kept('f1');
    r.kept('f1');
    expect(item()?.kept).toBe(true);
    expect(p.sent.filter((m) => m.t === 'saved')).toEqual([{ t: 'saved', id: 'f1' }]);
  });
});
