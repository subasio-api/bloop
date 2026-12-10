import { describe, expect, it, vi } from 'vitest';
import type { ClientMsg } from '@bloop/shared';
import { Door, type DoorHost } from './door.ts';
import type { Peer } from './peer.ts';

vi.mock('../lib/sound.ts', () => ({ bloop: () => {} }));
vi.mock('../room/alert.ts', () => ({ alertMe: () => {} }));
// Dev builds look for the test-only "allow everyone" switch.
vi.stubGlobal('localStorage', { getItem: () => null });

const peer = (id: string, key: string) =>
  ({ id, device: { key, name: 'x', kind: 'laptop' }, held: false, deferred: [], note() {}, finishHi() {} }) as unknown as Peer;

function door(only?: string) {
  const sent: ClientMsg[] = [];
  const gone: string[] = [];
  const peers = new Map<string, Peer>();
  const host: DoorHost = {
    note() {},
    signal: (m) => void sent.push(m),
    peer: (id) => peers.get(id),
    peers: () => [...peers.values()],
    gone: (p) => void gone.push(p.id),
    hangUp() {},
    onCtrl: async () => {},
    fail() {},
  };
  const d = new Door(host);
  d.only = only;
  d.setHost('token');
  return { d, sent, gone, peers };
}

describe('Door in a 1-on-1', () => {
  it('lets the one contact in by itself and turns anyone else away', () => {
    const { d, sent, gone, peers } = door('aa');
    for (const [id, key] of [['p1', 'aa'], ['p2', 'bb']] as const) {
      peers.set(id, peer(id, key));
      d.arrived(id, true);
      d.hold(peers.get(id)!);
    }
    expect(sent).toEqual([
      { t: 'approve', token: 'token', id: 'p1' },
      { t: 'deny', token: 'token', id: 'p2' },
    ]);
    expect(peers.get('p1')!.held).toBe(false);
    expect(gone).toEqual(['p2']);
    expect(d.isBlocked('p2')).toBe(true);
  });

  it('an ordinary room still asks the host', () => {
    const { d, sent, peers } = door();
    peers.set('p1', peer('p1', 'aa'));
    d.arrived('p1', true);
    d.hold(peers.get('p1')!);
    expect(sent).toEqual([]);
    expect(peers.get('p1')!.held).toBe(true);
  });
});
