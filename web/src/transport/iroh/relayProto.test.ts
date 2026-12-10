import { ed25519 } from '@noble/curves/ed25519.js';
import { describe, expect, it } from 'vitest';
import {
  Frame,
  MAX_DATAGRAM,
  canonicalUrl,
  challengeMessage,
  clientAuth,
  datagramTo,
  readFrame,
  relaySocketUrl,
} from './relayProto.ts';

const key = (n: number) => new Uint8Array(32).fill(n);

describe('iroh relay URLs', () => {
  it('dials /relay over ws or wss', () => {
    expect(relaySocketUrl('https://use1-1.relay.n0.iroh.link.')).toBe('wss://use1-1.relay.n0.iroh.link./relay');
    expect(relaySocketUrl('http://127.0.0.1:7449/')).toBe('ws://127.0.0.1:7449/relay');
    expect(relaySocketUrl('wss://r.example/base')).toBe('wss://r.example/base/relay');
  });

  it('signs the canonical form iroh-relay checks (RelayUrl::signature_canonical)', () => {
    expect(canonicalUrl('https://use1-1.relay.n0.iroh.link.')).toBe('https://use1-1.relay.n0.iroh.link/');
    expect(canonicalUrl('wss://Relay.Example.com.:443')).toBe('https://relay.example.com/');
    expect(canonicalUrl('http://127.0.0.1:7449')).toBe('http://127.0.0.1:7449/');
    expect(canonicalUrl('https://r.example:8443/x')).toBe('https://r.example:8443/x/');
    expect(() => canonicalUrl('ftp://r.example')).toThrow();
  });
});

describe('the relay handshake', () => {
  const secret = ed25519.utils.randomSecretKey();
  const challenge = Uint8Array.from({ length: 16 }, (_, i) => i);

  it('answers a challenge with its key and a signature bound to the relay URL', () => {
    const url = 'https://relay.example.com/';
    const f = clientAuth(secret, challenge, url);
    expect(f[0]).toBe(Frame.ClientAuth);
    expect(f.length).toBe(1 + 32 + 1 + 64);
    expect(f.subarray(1, 33)).toEqual(ed25519.getPublicKey(secret));
    expect(f[33]).toBe(64);
    const sig = f.subarray(34);
    expect(ed25519.verify(sig, challengeMessage(challenge, url), ed25519.getPublicKey(secret))).toBe(true);
    // Not valid for another relay, nor as an unbound (v2) signature.
    expect(ed25519.verify(sig, challengeMessage(challenge, 'https://other.example/'), ed25519.getPublicKey(secret))).toBe(false);
    expect(ed25519.verify(sig, challengeMessage(challenge), ed25519.getPublicKey(secret))).toBe(false);
  });

  it('reads the relay side of the handshake', () => {
    expect(readFrame(Uint8Array.of(Frame.ServerChallenge, ...challenge))).toEqual({ t: 'challenge', challenge });
    expect(readFrame(Uint8Array.of(Frame.ServerConfirmsAuth))).toEqual({ t: 'confirmed' });
    const reason = new TextEncoder().encode('not authorized');
    expect(readFrame(Uint8Array.of(Frame.ServerDeniesAuth, reason.length, ...reason))).toEqual({
      t: 'denied',
      reason: 'not authorized',
    });
    expect(() => readFrame(Uint8Array.of(Frame.ServerChallenge, 1, 2))).toThrow();
  });
});

describe('relay datagrams', () => {
  it('addresses a datagram to an endpoint id, with no ECN bits', () => {
    const f = datagramTo(key(7), Uint8Array.of(1, 2, 3));
    expect([...f]).toEqual([Frame.ClientToRelayDatagram, ...key(7), 0, 1, 2, 3]);
    expect(() => datagramTo(key(7).subarray(1), Uint8Array.of(1))).toThrow();
    expect(() => datagramTo(key(7), new Uint8Array(MAX_DATAGRAM + 1))).toThrow();
  });

  it('keeps the whole frame within the relay’s 64 KiB, as it requires', () => {
    expect(datagramTo(key(7), new Uint8Array(MAX_DATAGRAM)).length).toBe(64 * 1024);
  });

  it('reads single and batched datagrams with their sender', () => {
    expect(readFrame(Uint8Array.of(Frame.RelayToClientDatagram, ...key(3), 0, 9, 8))).toEqual({
      t: 'datagrams',
      from: key(3),
      datagrams: [Uint8Array.of(9, 8)],
    });
    // A batch: ECN, then the segment size (big endian), then segments; the last may be shorter.
    expect(readFrame(Uint8Array.of(Frame.RelayToClientDatagramBatch, ...key(4), 0, 0, 2, 1, 2, 3, 4, 5))).toEqual({
      t: 'datagrams',
      from: key(4),
      datagrams: [Uint8Array.of(1, 2), Uint8Array.of(3, 4), Uint8Array.of(5)],
    });
  });

  it('reads pings, departures and restarts, and passes over what it does not use', () => {
    expect(readFrame(Uint8Array.of(Frame.Ping, 1, 2, 3, 4, 5, 6, 7, 8))).toEqual({
      t: 'ping',
      payload: Uint8Array.of(1, 2, 3, 4, 5, 6, 7, 8),
    });
    expect(readFrame(Uint8Array.of(Frame.EndpointGone, ...key(5)))).toEqual({ t: 'gone', id: key(5) });
    expect(readFrame(Uint8Array.of(Frame.Restarting, 0, 0, 0, 0, 0, 0, 0, 0))).toEqual({ t: 'restarting' });
    expect(readFrame(Uint8Array.of(Frame.Status, 0))).toEqual({ t: 'other' });
    expect(readFrame(Uint8Array.of(Frame.Pong, 1, 2, 3, 4, 5, 6, 7, 8))).toEqual({ t: 'other' });
  });
});
