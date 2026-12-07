import { describe, expect, it } from 'vitest';
import { gather, relayServers, rows } from './diagnostics.ts';

const servers = [
  { urls: ['stun:s:3478'] },
  {
    urls: ['turn:t:3478?transport=udp', 'turn:t:3478?transport=tcp', 'turns:t:443?transport=tcp'],
    username: 'u',
    credential: 'c',
  },
];

describe('connection test', () => {
  it('splits relay urls by transport and keeps the credentials', () => {
    expect(relayServers(servers, 'udp')).toEqual([
      { urls: ['turn:t:3478?transport=udp'], username: 'u', credential: 'c' },
    ]);
    expect(relayServers(servers, 'tcp')[0].urls).toEqual(['turn:t:3478?transport=tcp']);
    expect(relayServers(servers, 'tls')[0].urls).toEqual(['turns:t:443?transport=tcp']);
    expect(relayServers([{ urls: 'stun:s' }], 'tls')).toEqual([]);
  });

  it('says what works, what is blocked and what was not tested', () => {
    const r = rows({ webrtc: true, online: true, local: true, udp: false, relay: { tls: true } });
    expect(r.map((x) => [x.id, x.status])).toEqual([
      ['local', 'works'],
      ['udp', 'blocked'],
      ['turn-udp', 'not tested'],
      ['turn-tcp', 'not tested'],
      ['turn-tls', 'works'],
    ]);
  });

  it('does not call the internet blocked while offline', () => {
    const r = rows({ webrtc: true, online: false, local: true, udp: false, relay: {} });
    expect(r.slice(1).every((x) => x.status === 'not tested')).toBe(true);
    expect(r[1].note).toBe('You’re offline.');
  });

  it('collects candidate types and survives an engine that throws', async () => {
    class Fake {
      onicecandidate?: (e: { candidate: { candidate: string } | null }) => void;
      createDataChannel() {}
      async createOffer() {
        return {};
      }
      async setLocalDescription() {
        this.onicecandidate!({ candidate: { candidate: 'candidate:1 1 udp 1 h 1 typ host' } });
        this.onicecandidate!({ candidate: null });
      }
      close() {}
    }
    const found = await gather({}, 50, Fake as unknown as typeof RTCPeerConnection);
    expect([...found]).toEqual(['host']);
    class Broken {
      constructor() {
        throw new Error('no');
      }
    }
    expect((await gather({}, 50, Broken as unknown as typeof RTCPeerConnection)).size).toBe(0);
  });
});
