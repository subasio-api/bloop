import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { describe, expect, it } from 'vitest';
import { SignalMix, hostTokenFor } from './signalMix.ts';

const W = 0;
const N = 1;

function mix() {
  const app: ServerMsg[] = [];
  const sent: [number, ClientMsg][] = [];
  const closed: number[] = [];
  const reach: string[] = [];
  const m = new SignalMix(
    [
      { name: 'worker', frames: true },
      { name: 'nostr', frames: false },
    ],
    {
      toApp: (x) => app.push(x),
      toBackend: (i, x) => sent.push([i, x]),
      closeBackend: (i) => closed.push(i),
      framesReach: (id) => reach.push(id),
    },
  );
  return { m, app, sent, closed, reach };
}

describe('SignalMix', () => {
  it('a device on both backends arrives once and leaves when the last one says so', () => {
    const { m, app } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(W, { t: 'peers', ids: [] });
    m.fromBackend(N, { t: 'peers', ids: [] });
    m.fromBackend(W, { t: 'join', id: 'B' });
    m.fromBackend(N, { t: 'join', id: 'B' });
    m.fromBackend(W, { t: 'leave', id: 'B' });
    expect(app.filter((x) => x.t !== 'peers')).toEqual([{ t: 'join', id: 'B' }]);
    m.fromBackend(N, { t: 'leave', id: 'B' });
    expect(app.at(-1)).toEqual({ t: 'leave', id: 'B' });
  });

  it('gives the app one list; a later backend adds only who is new (no handshake restarts)', () => {
    const { m, app } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(N, { t: 'peers', ids: ['A'] });
    m.fromBackend(W, { t: 'peers', ids: ['A', 'C'] });
    expect(app).toEqual([
      { t: 'peers', ids: ['A'] },
      { t: 'join', id: 'C' },
    ]);
  });

  it('sends a handshake message once, through the first backend that shows its recipient', () => {
    const { m, sent } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(N, { t: 'peers', ids: ['A'] });
    m.fromApp({ t: 'relay', to: 'A', data: 1 });
    m.fromBackend(W, { t: 'join', id: 'A' });
    m.fromApp({ t: 'relay', to: 'A', data: 2 });
    expect(sent).toEqual([
      [N, { t: 'relay', to: 'A', data: 1 }],
      [W, { t: 'relay', to: 'A', data: 2 }],
    ]);
    expect(m.framesTo('A')).toBe(W);
    expect(m.framesTo('B')).toBe(-1);
  });

  it('relay frames only where the Worker shows the device, said as soon as it does', () => {
    const { m, reach } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(N, { t: 'peers', ids: ['A'] });
    expect(m.framesTo('A')).toBe(-1);
    m.fromBackend(W, { t: 'peers', ids: ['A'] });
    m.fromBackend(W, { t: 'join', id: 'A' });
    expect(m.framesTo('A')).toBe(W);
    expect(reach).toEqual(['A']);
    m.closed(W);
    m.fromBackend(W, { t: 'join', id: 'A' });
    expect(m.framesTo('A')).toBe(-1); // not open
  });

  it('the host keeps one token for the app and gives each backend its own', () => {
    const { m, app, sent } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(W, { t: 'host', token: 'wt' });
    m.fromBackend(N, { t: 'host', token: 'nt' });
    const token = (app.at(-1) as { token: string }).token;
    expect(hostTokenFor(token, 'worker')).toBe('wt');
    expect(hostTokenFor(token, 'nostr')).toBe('nt');
    expect(m.query(W, { mode: 'rejoin', host: token })).toEqual({ mode: 'rejoin', host: 'wt' });
    m.fromApp({ t: 'lock', token, on: true });
    expect(sent).toEqual([
      [W, { t: 'lock', token: 'wt', on: true }],
      [N, { t: 'lock', token: 'nt', on: true }],
    ]);
  });

  it('a reloaded host keeps every backend’s token while the first one answers', () => {
    const { m, app } = mix();
    expect(m.query(W, { mode: 'join', host: 'worker:wt,nostr:nt' })).toEqual({ mode: 'join', host: 'wt' });
    m.opened(W);
    m.fromBackend(W, { t: 'host', token: 'wt' });
    expect(app.at(-1)).toEqual({ t: 'host', token: 'worker:wt,nostr:nt' });
    // Nostr opens later, with whatever the app now holds.
    expect(m.query(N, { mode: 'join', host: 'worker:wt,nostr:nt' })).toEqual({ mode: 'join', host: 'nt' });
  });

  it('the lock holds on a backend that starts unlocked after the host locked the room', () => {
    const { m, app, sent } = mix();
    m.opened(W);
    m.fromBackend(W, { t: 'host', token: 'wt' });
    m.fromApp({ t: 'lock', token: (app.at(-1) as { token: string }).token, on: true });
    m.fromBackend(W, { t: 'lock', on: true });
    m.opened(N);
    m.fromBackend(N, { t: 'host', token: 'nt' });
    m.fromBackend(N, { t: 'lock', on: false });
    expect(sent.at(-1)).toEqual([N, { t: 'lock', token: 'nt', on: true }]);
    expect(app.filter((x) => x.t === 'lock')).toEqual([{ t: 'lock', on: true }]);
  });

  it('a host token from before the mix is the Worker’s; a backend without one makes the room', () => {
    const { m } = mix();
    expect(hostTokenFor('old', 'worker')).toBe('old');
    expect(hostTokenFor('old', 'nostr')).toBeUndefined();
    expect(m.query(N, { mode: 'rejoin', host: 'old' })).toEqual({ mode: 'create' });
    expect(m.query(N, { mode: 'join' })).toEqual({ mode: 'join' });
  });

  it('Allow goes where the newcomer waits, and a device let in once is let in elsewhere by itself', () => {
    const { m, app, sent } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(W, { t: 'host', token: 'wt' });
    m.fromBackend(N, { t: 'host', token: 'nt' });
    const token = (app.at(-1) as { token: string }).token;
    m.fromBackend(W, { t: 'peers', ids: [], pending: [] });
    m.fromBackend(N, { t: 'peers', ids: [], pending: [] });
    m.fromBackend(W, { t: 'join', id: 'G', pending: true });
    m.fromApp({ t: 'approve', token, id: 'G' });
    expect(sent).toEqual([[W, { t: 'approve', token: 'wt', id: 'G' }]]);
    // It shows up waiting on Nostr later: no second question, Nostr is told.
    m.fromBackend(N, { t: 'join', id: 'G', pending: true });
    expect(sent.at(-1)).toEqual([N, { t: 'approve', token: 'nt', id: 'G' }]);
    expect(app.filter((x) => x.t === 'join')).toEqual([{ t: 'join', id: 'G', pending: true }]);
  });

  it('a guest let in on one backend is not sent back to waiting by another', () => {
    const { m, app } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(W, { t: 'peers', ids: ['H'] });
    m.fromBackend(W, { t: 'pending' });
    m.fromBackend(W, { t: 'approved', ids: [] });
    m.fromBackend(N, { t: 'peers', ids: ['H'] });
    m.fromBackend(N, { t: 'pending' });
    expect(app.filter((x) => x.t === 'pending')).toHaveLength(1);
  });

  it('a refusal counts only once no backend has the room or may still answer', () => {
    const { m, app, closed } = mix();
    m.opened(W);
    m.fromBackend(W, { t: 'error', code: 'no-room' });
    expect(closed).toEqual([W]);
    // Nostr hasn't answered yet: the room may be there.
    expect(app).toEqual([]);
    m.opened(N);
    m.fromBackend(N, { t: 'peers', ids: ['H'] });
    expect(app).toEqual([{ t: 'peers', ids: ['H'] }]);
  });

  it('when every backend refuses, the app hears the most telling reason', () => {
    const { m, app } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(N, { t: 'error', code: 'no-room' });
    expect(app).toEqual([]);
    m.fromBackend(W, { t: 'error', code: 'room-locked' });
    expect(app).toEqual([{ t: 'error', code: 'room-locked' }]);
  });

  it('a backend that never connects does not hold up a refusal', () => {
    const { m, app } = mix();
    m.closed(W); // the Worker is out of reach
    m.opened(N);
    m.fromBackend(N, { t: 'error', code: 'no-room' });
    expect(app).toEqual([{ t: 'error', code: 'no-room' }]);
  });

  it('the host turning a device away holds everywhere', () => {
    const { m, app } = mix();
    m.opened(W);
    m.opened(N);
    m.fromBackend(N, { t: 'error', code: 'denied' });
    expect(app).toEqual([{ t: 'error', code: 'denied' }]);
  });

  it('the app waits only when every backend is lost', () => {
    const { m } = mix();
    m.opened(W);
    m.opened(N);
    expect(m.closed(W)).toBe(false);
    expect(m.closed(N)).toBe(true);
  });
});
