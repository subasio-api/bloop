import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';

// Hashing, sounds and confetti are not what is checked here.
vi.mock('../lib/storage.ts', () => ({ hashFile: async () => 'h' }));
vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../lib/confetti.ts', () => ({ celebrate: () => {} }));

const { Sender } = await import('./sender.ts');
const { useSent } = await import('./sentLog.ts');
const { inFolder } = await import('./outgoing.ts');

/** A device that is here, as far as renames go: what it was sent. Nothing is offered to it. */
function listener() {
  const sent: Ctrl[] = [];
  return { sent, send: (m: Ctrl) => void sent.push(m) } as unknown as Peer & { sent: Ctrl[] };
}

const sentItem = (name: string) => useSent.getState().items.find((i) => i.name === name)!;

beforeEach(() => useSent.setState({ items: [] }));

describe('Sender: the sent list', () => {
  it('lists each file with its state for every device', async () => {
    const sender = new Sender(() => undefined, null);
    await sender.sendFiles([new File(['a'], 'a.txt')], ['k-alex', 'k-sam']);
    expect(sentItem('a.txt').to).toEqual({ 'k-alex': 'queued', 'k-sam': 'queued' });
    expect(sentItem('a.txt').folder).toBeUndefined();
  });

  it('files of a folder carry their folder and share one batch; loose files have neither', async () => {
    const sender = new Sender(() => undefined, null);
    const a = inFolder(new File(['a'], 'a.txt'), 'Trip/a.txt');
    const b = inFolder(new File(['b'], 'b.txt'), 'Trip/day 1/b.txt');
    await sender.sendFiles([a, b, new File(['c'], 'c.txt')], ['k-alex']);
    expect(sentItem('a.txt').folder).toBe('Trip');
    expect(sentItem('b.txt').folder).toBe('Trip/day 1');
    expect(sentItem('a.txt').batch).toBeDefined();
    expect(sentItem('a.txt').batch).toBe(sentItem('b.txt').batch);
    expect(sentItem('c.txt').batch).toBeUndefined();
  });

  it('a "Saved" receipt counts only from a device the file went to', async () => {
    const sender = new Sender(() => undefined, null);
    await sender.sendFiles([new File(['a'], 'a.txt')], ['k-alex']);
    const { id } = sentItem('a.txt');
    sender.receipt('k-eve', id);
    expect(sentItem('a.txt').to).toEqual({ 'k-alex': 'queued' });
    sender.receipt('k-alex', id);
    expect(sentItem('a.txt').to).toEqual({ 'k-alex': 'saved' });
  });
});

describe('Sender: rename for this transfer', () => {
  it('renames a file not accepted yet, and tells the devices it may have been offered to', async () => {
    const alex = listener();
    const sender = new Sender((k) => (k === 'k-alex' ? alex : undefined), null);
    // Offering needs a real connection; with none, the file stays queued.
    vi.spyOn(sender, 'pump').mockImplementation(() => {});
    const file = new File(['a'], 'a.txt');
    await sender.sendFiles([file], ['k-alex']);
    const { id } = sentItem('a.txt');
    expect(sender.rename(id, '  b.txt ')).toBe(true);
    expect(sentItem('b.txt').id).toBe(id);
    expect(alex.sent).toEqual([{ t: 'rename', id, name: 'b.txt' }]);
    // The name on this device's disk is untouched.
    expect(file.name).toBe('a.txt');
  });

  it('refuses an empty name, an unknown file, or once a device has it', async () => {
    const sender = new Sender(() => undefined, null);
    vi.spyOn(sender, 'pump').mockImplementation(() => {});
    await sender.sendFiles([new File(['a'], 'a.txt')], ['k-alex']);
    const { id } = sentItem('a.txt');
    expect(sender.rename(id, '  ')).toBe(false);
    expect(sender.rename('nope', 'x.txt')).toBe(false);
    sender.receipt('k-alex', id);
    expect(sender.rename(id, 'x.txt')).toBe(false);
    expect(sentItem('a.txt')).toBeDefined();
  });
});

describe('Sender: send this first', () => {
  it('moves the files ahead for every device', async () => {
    const sender = new Sender(() => undefined, null);
    await sender.sendFiles([new File(['a'], 'a.txt'), new File(['b'], 'b.txt')], ['k-alex']);
    const b = sentItem('b.txt').id;
    sender.first([b]);
    // The head of the queue is the file whose progress shows.
    expect((sender as unknown as { outbox: { head(k: string): { offer: { id: string } } } }).outbox.head('k-alex').offer.id).toBe(b);
  });
});
