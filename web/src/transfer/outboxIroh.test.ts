/**
 * Files waiting for someone who isn't here (the outbox) go app to app over iroh once that person's app
 * connects: only the picked path was kept, Rust reads it, the receiving app fetches it, and the parcel
 * leaves the list only when the transfer is settled. The real `Sender` and `Receiver` (see `appRig.ts`).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../lib/storage.ts', () => ({
  storage: { quota: async () => null, remove: async () => {} },
  sealedStorage: { size: async () => 0, write: vi.fn(async () => {}), hash: async () => '', remove: async () => {} },
  hashFile: async () => 'hash',
}));
vi.mock('./cipher.ts', () => ({ cipher: { seal: async (_: string, c: Uint8Array) => c, end: async () => {} } }));
vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../lib/confetti.ts', () => ({ celebrate: () => {} }));
vi.mock('../room/alert.ts', () => ({ alertMe: () => {} }));

const { DOWNLOADS, RECEIVER, apps, rig, until } = await import('./appRig.ts');
const { device } = await import('./outboxRig.ts');
const { Flusher } = await import('./outboxFlush.ts');
const { useBloop } = await import('../store.ts');

beforeEach(() => {
  useBloop.setState({ inbox: [], transferErrors: [], sending: {}, askFirst: false, autoAcceptVerified: true, verified: [] });
  vi.spyOn(console, 'info').mockImplementation(() => {});
});

describe('the outbox over iroh', () => {
  it('keeps a picked path across a reload and sends it when the other app connects', async () => {
    const net = apps();
    const [a, b] = [net.app(), net.app({ hold: false })];
    const r = rig(a, b);
    const dev = device();
    const before = await dev.open();
    const f = net.pick('notes.pdf', 500);
    await before.queue(RECEIVER, f);
    expect(dev.copies.size).toBe(0);

    // Reload while the other app is away: still waiting, nothing was read or offered.
    const outbox = await dev.open();
    expect(outbox.for(RECEIVER).map((p) => p.name)).toEqual(['notes.pdf']);
    expect(a.read).not.toHaveBeenCalled();
    const flusher = new Flusher(outbox, (file, key, settled) => void r.sender.sendFiles([file], [key], settled));

    // The other app connects: the offer goes with an iroh ticket, the receiving app fetches it.
    const link = r.connect();
    await flusher.flush(RECEIVER);
    await until(() => b.saved.size === 1);
    expect([...b.saved.keys()]).toEqual([`${DOWNLOADS}/notes.pdf`]);
    expect(link.toReceiver.offers[0].ticket).toBeTruthy();
    await until(() => outbox.for(RECEIVER).length === 0);
    expect(dev.rows.size).toBe(0);
    // The webview never read a byte of it.
    expect(a.read).not.toHaveBeenCalled();
    expect(useBloop.getState().transferErrors).toEqual([]);
  });

  it('stays waiting when the connection drops before the other app took it', async () => {
    useBloop.setState({ askFirst: true, autoAcceptVerified: false });
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    const dev = device();
    const outbox = await dev.open();
    await outbox.queue(RECEIVER, net.pick('plan.pdf', 300));
    const flusher = new Flusher(outbox, (file, key, settled) => void r.sender.sendFiles([file], [key], settled));
    const first = r.connect();
    await flusher.flush(RECEIVER);
    await until(() => first.toReceiver.offers.length === 1);
    r.drop();
    // Nobody answered: it is still in the list, and a fresh page would send it again.
    expect(outbox.for(RECEIVER)).toHaveLength(1);
    expect((await dev.open()).for(RECEIVER)).toHaveLength(1);
    expect(b.saved.size).toBe(0);
  });
});
