/**
 * The app-to-app (iroh) path keeps what already exists on the old one: the send queue (a few at
 * once, kept through a lost connection), the accept rules (ask first, verified devices, Decline),
 * the sender's Cancel, and saving into the app's download folder. The real `Sender` and `Receiver`,
 * with each app's Rust side faked (`appRig.ts`).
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

const { AT_ONCE } = await import('./sendQueue.ts');
const { DOWNLOADS, RECEIVER, SENDER, apps, rig, until } = await import('./appRig.ts');
const { useBloop } = await import('../store.ts');
const { sealedStorage } = await import('../lib/storage.ts');

const inbox = () => useBloop.getState().inbox;
const item = (name: string) => inbox().find((i) => i.file?.name === name)?.file;
const noErrors = () => expect(useBloop.getState().transferErrors).toEqual([]);

beforeEach(() => {
  useBloop.setState({ inbox: [], transferErrors: [], sending: {}, askFirst: false, autoAcceptVerified: true, verified: [] });
  vi.spyOn(console, 'info').mockImplementation(() => {});
});

describe('queued sends over iroh', () => {
  it(`goes ${AT_ONCE} at a time, each with its own ticket, the rest as those finish`, async () => {
    const net = apps();
    const [a, b] = [net.app(), net.app({ hold: true })];
    const r = rig(a, b);
    const link = r.connect();
    const files = ['a.pdf', 'b.pdf', 'c.pdf', 'd.pdf', 'e.pdf', 'f.pdf'].map((n) => net.pick(n, 10_000_000));
    await r.sender.sendFiles(files, [RECEIVER]);
    await until(() => b.held.size === AT_ONCE);
    expect(link.toReceiver.offers).toHaveLength(AT_ONCE);
    expect(new Set(link.toReceiver.offers.map((o) => o.ticket)).size).toBe(AT_ONCE);
    expect(b.accept).toHaveBeenCalledTimes(AT_ONCE);
    b.finishOne();
    await until(() => b.accept.mock.calls.length === AT_ONCE + 1);
    while (b.saved.size < files.length) {
      await until(() => b.held.size > 0);
      b.finishOne();
    }
    await until(() => !r.sender.transferring());
    expect([...b.saved.keys()].sort()).toEqual(files.map((f) => `${DOWNLOADS}/${f.path}`));
    expect(inbox().every((i) => i.file?.status === 'done')).toBe(true);
    // Read only in Rust: the webview never read a byte, and no ticket is left behind.
    expect(a.read).not.toHaveBeenCalled();
    expect(net.offers.size).toBe(0);
    noErrors();
  });

  it('a file stays queued through a lost connection and is offered again with a new ticket', async () => {
    useBloop.setState({ askFirst: true, autoAcceptVerified: false });
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    const first = r.connect();
    await r.sender.sendFiles([net.pick('plan.pdf', 300)], [RECEIVER]);
    await until(() => item('plan.pdf')?.status === 'offered');
    const old = first.toReceiver.offers[0].ticket!;
    r.drop();
    // The old ticket is taken back, so it can't be fetched any more.
    await until(() => !net.offers.has(old));
    const second = r.connect();
    await until(() => second.toReceiver.offers.length === 1);
    expect(second.toReceiver.offers[0].ticket).not.toBe(old);
    r.receiver.acceptOffer(inbox()[0].id);
    await until(() => item('plan.pdf')?.status === 'done');
    expect(b.accept).toHaveBeenCalledOnce();
    expect(b.accept).toHaveBeenCalledWith(second.toReceiver.offers[0].ticket, undefined);
    await until(() => !r.sender.transferring());
    noErrors();
  });

  it('a connection lost mid-fetch: the fetch carries on, the file is saved and confirmed once', async () => {
    const net = apps();
    const [a, b] = [net.app(), net.app({ hold: true })];
    const r = rig(a, b);
    r.connect();
    await r.sender.sendFiles([net.pick('movie.mkv', 900)], [RECEIVER]);
    await until(() => b.held.size === 1);
    r.drop();
    const second = r.connect();
    // Offered again on the new connection; the app is already fetching it, so it doesn't start over.
    await until(() => second.toReceiver.offers.length === 1);
    b.finishOne();
    await until(() => !r.sender.transferring());
    expect(b.accept).toHaveBeenCalledOnce();
    expect(b.saved.size).toBe(1);
    expect(second.toSender.sent.filter((m) => m.t === 'ok')).toHaveLength(1);
    expect(net.offers.size).toBe(0);
    noErrors();
  });

  it('the sender’s Cancel stops the receiving app, and the next queued file goes', async () => {
    const net = apps();
    const [a, b] = [net.app(), net.app({ hold: true })];
    const r = rig(a, b);
    r.connect();
    const files = ['1.bin', '2.bin', '3.bin', '4.bin', '5.bin'].map((n) => net.pick(n, 10_000_000));
    await r.sender.sendFiles(files, [RECEIVER]);
    await until(() => b.held.size === AT_ONCE);
    r.sender.cancel(RECEIVER);
    // The first file's offer is cancelled in the sending app; the receiving app drops its fetch.
    expect(a.cancel).toHaveBeenCalledWith('send-1');
    await until(() => b.cancel.mock.calls.length === 1 && item('1.bin') === undefined);
    await until(() => b.accept.mock.calls.length === AT_ONCE + 1);
    while (b.saved.size < files.length - 1) {
      await until(() => b.held.size > 0);
      b.finishOne();
    }
    await until(() => !r.sender.transferring());
    expect(b.saved.has(`${DOWNLOADS}/1.bin`)).toBe(false);
    expect(b.saved.size).toBe(4);
    noErrors();
  });
});

describe('accept rules over iroh', () => {
  it('ask first: nothing is fetched until Accept', async () => {
    useBloop.setState({ askFirst: true });
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    r.connect();
    await r.sender.sendFiles([net.pick('tax.pdf', 70)], [RECEIVER]);
    await until(() => item('tax.pdf')?.status === 'offered');
    await new Promise((w) => setTimeout(w, 30));
    expect(b.accept).not.toHaveBeenCalled();
    expect(b.saved.size).toBe(0);
    r.receiver.acceptOffer(inbox()[0].id);
    await until(() => item('tax.pdf')?.status === 'done');
    expect(b.saved.size).toBe(1);
  });

  it('Decline: never fetched, the ticket is taken back, no error', async () => {
    useBloop.setState({ askFirst: true });
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    const link = r.connect();
    await r.sender.sendFiles([net.pick('no.exe', 10)], [RECEIVER]);
    await until(() => item('no.exe')?.status === 'offered');
    const ticket = link.toReceiver.offers[0].ticket!;
    r.receiver.declineOffer(inbox()[0].id);
    await until(() => !r.sender.transferring());
    expect(net.offers.has(ticket)).toBe(false);
    expect(a.withdraw).toHaveBeenCalledWith('send-1');
    expect(b.accept).not.toHaveBeenCalled();
    expect(inbox()).toEqual([]);
    noErrors();
  });

  it('my verified devices arrive without asking; with that switched off they ask too', async () => {
    useBloop.setState({ askFirst: true, autoAcceptVerified: true, verified: [SENDER] });
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    r.connect();
    await r.sender.sendFiles([net.pick('mine.txt', 20)], [RECEIVER]);
    await until(() => item('mine.txt')?.status === 'done');

    useBloop.setState({ autoAcceptVerified: false });
    await r.sender.sendFiles([net.pick('asked.txt', 20)], [RECEIVER]);
    await until(() => item('asked.txt')?.status === 'offered');
    expect(b.accept).toHaveBeenCalledOnce();

    // Someone else, not verified, is asked about even with the switch on.
    useBloop.setState({ autoAcceptVerified: true, verified: ['k-someone-else'] });
    await r.sender.sendFiles([net.pick('stranger.txt', 20)], [RECEIVER]);
    await until(() => item('stranger.txt')?.status === 'offered');
    expect(b.accept).toHaveBeenCalledOnce();
  });
});

describe('where it is saved', () => {
  it('into the receiving app’s download folder, not the browser storage', async () => {
    const net = apps();
    const [a, b] = [net.app(), net.app()];
    const r = rig(a, b);
    r.connect();
    await r.sender.sendFiles([net.pick('photo.jpg', 64)], [RECEIVER]);
    await until(() => item('photo.jpg')?.status === 'done');
    // The inbox shows "In Downloads" (with this path) instead of a Save button.
    expect(item('photo.jpg')).toMatchObject({ native: true, store: '', saved: `${DOWNLOADS}/photo.jpg` });
    expect(b.saved.get(`${DOWNLOADS}/photo.jpg`)).toEqual(net.disk.get('photo.jpg'));
    expect(sealedStorage.write).not.toHaveBeenCalled();
  });
});
