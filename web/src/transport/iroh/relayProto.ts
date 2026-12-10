// The iroh relay's WebSocket protocol (iroh-relay 1.6, `protos/handshake.rs` and `protos/relay.rs`),
// spoken from the browser without iroh itself (item 69: iroh needs a C compiler to build for the web).
// Every WebSocket message is one frame: a frame type (a QUIC varint, one byte for all of these), then
// its body. The relay sees endpoint ids (random keys made for one session) and sealed bytes.
import { ed25519 } from '@noble/curves/ed25519.js';
import { blake3 } from '@noble/hashes/blake3.js';
import { concatBytes, utf8ToBytes } from '@noble/hashes/utils.js';

export const Frame = {
  ServerChallenge: 0,
  ClientAuth: 1,
  ServerConfirmsAuth: 2,
  ServerDeniesAuth: 3,
  ClientToRelayDatagram: 4,
  RelayToClientDatagram: 6,
  RelayToClientDatagramBatch: 7,
  EndpointGone: 8,
  Ping: 9,
  Pong: 10,
  Health: 11,
  Restarting: 12,
  Status: 13,
} as const;

/** Newest first. v3 binds the handshake signature to the relay's URL; v2 is for older relays. */
export const PROTOCOLS = ['iroh-relay-v3', 'iroh-relay-v2'];
const KEY = 32;
/**
 * Largest datagram the relay carries: a whole frame, its type, the receiver's id and the ECN byte
 * included, is at most `MAX_PACKET_SIZE` (64 KiB); a bigger one ends the connection.
 */
export const MAX_DATAGRAM = 64 * 1024 - 1 - KEY - 1;

const CHALLENGE_V1 = utf8ToBytes('iroh-relay handshake v1 challenge signature');
const CHALLENGE_V3 = utf8ToBytes('iroh-relay handshake v3 challenge signature');

/** The relay's WebSocket address: `https://h/` (or `wss://h`) becomes `wss://h/relay`. */
export function relaySocketUrl(relayUrl: string): string {
  const u = new URL(relayUrl);
  u.protocol = u.protocol === 'http:' || u.protocol === 'ws:' ? 'ws:' : 'wss:';
  if (!u.pathname.endsWith('/')) u.pathname += '/';
  u.pathname += 'relay';
  return u.toString();
}

/** `RelayUrl::signature_canonical`: http(s) scheme, no trailing dot or default port, path ending in `/`. */
export function canonicalUrl(relayUrl: string): string {
  const u = new URL(relayUrl);
  const tls = u.protocol === 'https:' || u.protocol === 'wss:';
  if (!tls && u.protocol !== 'http:' && u.protocol !== 'ws:') throw new Error(`not a relay URL: ${relayUrl}`);
  const host = u.hostname.replace(/\.$/, '');
  const port = u.port && u.port !== (tls ? '443' : '80') ? `:${u.port}` : '';
  const path = u.pathname.endsWith('/') ? u.pathname : `${u.pathname}/`;
  return `${tls ? 'https' : 'http'}://${host}${port}${path}`;
}

/** What the client signs for a challenge: v3 binds the relay's URL, v2 (`url` undefined) does not. */
export function challengeMessage(challenge: Uint8Array, url?: string): Uint8Array {
  return url === undefined
    ? blake3(challenge, { context: CHALLENGE_V1 })
    : blake3(concatBytes(challenge, utf8ToBytes(url)), { context: CHALLENGE_V3 });
}

/** `ClientAuth` in postcard: the 32-byte public key, then the signature as bytes (length 64, then them). */
export function clientAuth(secret: Uint8Array, challenge: Uint8Array, url?: string): Uint8Array {
  const sig = ed25519.sign(challengeMessage(challenge, url), secret);
  return concatBytes(Uint8Array.of(Frame.ClientAuth), ed25519.getPublicKey(secret), Uint8Array.of(64), sig);
}

/** A datagram for `to` (its endpoint id): no ECN bits, one datagram. */
export function datagramTo(to: Uint8Array, bytes: Uint8Array): Uint8Array {
  if (to.length !== KEY) throw new Error('an endpoint id is 32 bytes');
  if (bytes.length > MAX_DATAGRAM) throw new Error('datagram too large');
  const out = new Uint8Array(1 + KEY + 1 + bytes.length);
  out[0] = Frame.ClientToRelayDatagram;
  out.set(to, 1);
  out.set(bytes, 2 + KEY);
  return out;
}

export const pong = (payload: Uint8Array) => concatBytes(Uint8Array.of(Frame.Pong), payload);

/** What a frame from the relay means to the client. */
export type FromRelay =
  | { t: 'challenge'; challenge: Uint8Array }
  | { t: 'confirmed' }
  | { t: 'denied'; reason: string }
  | { t: 'datagrams'; from: Uint8Array; datagrams: Uint8Array[] }
  | { t: 'gone'; id: Uint8Array }
  | { t: 'ping'; payload: Uint8Array }
  | { t: 'restarting' }
  | { t: 'other' };

/** Reads one frame from the relay. Throws on a malformed one. */
export function readFrame(buf: Uint8Array): FromRelay {
  const type = buf[0];
  const body = buf.subarray(1);
  const need = (n: number) => {
    if (body.length < n) throw new Error(`relay frame ${type} too short`);
  };
  switch (type) {
    case Frame.ServerChallenge:
      need(16);
      return { t: 'challenge', challenge: body.slice(0, 16) };
    case Frame.ServerConfirmsAuth:
      return { t: 'confirmed' };
    case Frame.ServerDeniesAuth:
      return { t: 'denied', reason: readString(body) };
    case Frame.RelayToClientDatagram:
      need(KEY + 1);
      return { t: 'datagrams', from: body.slice(0, KEY), datagrams: [body.slice(KEY + 1)] };
    case Frame.RelayToClientDatagramBatch: {
      need(KEY + 3);
      const size = (body[KEY + 1] << 8) | body[KEY + 2];
      const all = body.subarray(KEY + 3);
      const datagrams: Uint8Array[] = [];
      if (size === 0) datagrams.push(all.slice());
      else for (let i = 0; i < all.length; i += size) datagrams.push(all.slice(i, i + size));
      return { t: 'datagrams', from: body.slice(0, KEY), datagrams };
    }
    case Frame.EndpointGone:
      need(KEY);
      return { t: 'gone', id: body.slice(0, KEY) };
    case Frame.Ping:
      need(8);
      return { t: 'ping', payload: body.slice(0, 8) };
    case Frame.Restarting:
      return { t: 'restarting' };
    default:
      return { t: 'other' };
  }
}

/** A postcard string: varint length, then UTF-8. */
function readString(b: Uint8Array): string {
  let len = 0;
  let shift = 0;
  let i = 0;
  for (; i < b.length && i < 5; i++) {
    len |= (b[i] & 0x7f) << shift;
    shift += 7;
    if (!(b[i] & 0x80)) break;
  }
  return new TextDecoder().decode(b.subarray(i + 1, i + 1 + len));
}
