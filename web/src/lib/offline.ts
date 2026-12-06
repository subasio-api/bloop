import { b64, unb64, type Box } from './crypto.ts';

/**
 * Offline pairing: two devices trade short text payloads (shown as QR codes) instead of using a
 * signaling server. This file only does the encoding: shrinking an SDP to what a data-channel
 * connection needs, deflating it, and packing the handshake messages into one scannable string.
 */

/** What a data-channel-only SDP needs; everything else is rebuilt from a fixed template. */
export interface PackedSdp {
  /** offer or answer */
  y: 'o' | 'a';
  /** ICE username fragment and password */
  u: string;
  p: string;
  /** DTLS fingerprint: base64url of the sha-256 bytes, or the raw "alg HEX" string for other hashes */
  f: string;
  /** DTLS role */
  s: string;
  /** SCTP port and max message size */
  n: number;
  x: number;
  /** candidates without the "candidate:" prefix */
  c: string[];
}

const MAX_CANDIDATES = 6;
const line = (sdp: string, re: RegExp) => sdp.match(re)?.[1]?.trim() ?? '';

/** UDP candidates only; link-local IPv6 never works across devices, and TCP ones just cost QR space. */
function keepCandidate(c: string): boolean {
  const f = c.split(' ');
  return f[2]?.toLowerCase() === 'udp' && !/^fe80:/i.test(f[4] ?? '');
}

export function packSdp(d: { type: string; sdp?: string }): PackedSdp {
  const sdp = d.sdp ?? '';
  const fp = line(sdp, /^a=fingerprint:(.+)$/im);
  const m = fp.match(/^sha-256 ((?:[0-9a-f]{2}:){31}[0-9a-f]{2})$/i);
  const cands = [...sdp.matchAll(/^a=candidate:(.+)$/gim)]
    .map((x) => x[1].trim())
    .filter(keepCandidate);
  // Prefer host candidates (same Wi-Fi), then the rest, and cap the count so the QR stays readable.
  cands.sort((a, b) => Number(/ typ host/.test(b)) - Number(/ typ host/.test(a)));
  return {
    y: d.type === 'offer' ? 'o' : 'a',
    u: line(sdp, /^a=ice-ufrag:(.+)$/im),
    p: line(sdp, /^a=ice-pwd:(.+)$/im),
    f: m ? hexToB64(m[1]) : fp,
    s: line(sdp, /^a=setup:(.+)$/im) || 'actpass',
    n: Number(line(sdp, /^a=sctp-port:(.+)$/im)) || 5000,
    x: Number(line(sdp, /^a=max-message-size:(.+)$/im)) || 262144,
    c: cands.slice(0, MAX_CANDIDATES),
  };
}

export function unpackSdp(p: PackedSdp): { type: 'offer' | 'answer'; sdp: string } {
  const fp = p.f.includes(' ') ? p.f : `sha-256 ${b64ToHex(p.f)}`;
  const sdp =
    [
      'v=0',
      'o=- 1 2 IN IP4 127.0.0.1',
      's=-',
      't=0 0',
      'a=group:BUNDLE 0',
      'a=msid-semantic: WMS',
      'm=application 9 UDP/DTLS/SCTP webrtc-datachannel',
      'c=IN IP4 0.0.0.0',
      `a=ice-ufrag:${p.u}`,
      `a=ice-pwd:${p.p}`,
      `a=fingerprint:${fp}`,
      `a=setup:${p.s}`,
      'a=mid:0',
      `a=sctp-port:${p.n}`,
      `a=max-message-size:${p.x}`,
      ...p.c.map((c) => `a=candidate:${c}`),
      'a=end-of-candidates',
    ].join('\r\n') + '\r\n';
  return { type: p.y === 'o' ? 'offer' : 'answer', sdp };
}

const toUrl = (s: string) => s.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const fromUrl = (s: string) => {
  const t = s.replace(/-/g, '+').replace(/_/g, '/');
  return t + '='.repeat((4 - (t.length % 4)) % 4);
};
const hexToB64 = (hex: string) =>
  toUrl(b64(Uint8Array.from(hex.split(':'), (h) => parseInt(h, 16))));
const b64ToHex = (s: string) =>
  Array.from(unb64(fromUrl(s)), (b) => b.toString(16).padStart(2, '0').toUpperCase()).join(':');

async function pipe(bytes: Uint8Array, stream: CompressionStream | DecompressionStream) {
  const w = stream.writable.getWriter();
  w.write(bytes as BufferSource).catch(() => {});
  w.close().catch(() => {});
  return new Uint8Array(await new Response(stream.readable).arrayBuffer());
}
export const deflate = (b: Uint8Array) => pipe(b, new CompressionStream('deflate-raw'));
export const inflate = (b: Uint8Array) => pipe(b, new DecompressionStream('deflate-raw'));

/** A message of the normal handshake, as relayed through the server online or carried by QR codes here. */
export type Relay =
  | { k: 'pake'; m: string }
  | { k: 'hello' | 'sdp' | 'ice' | 'relay-on'; box: Box; z?: 1 };

const KINDS = ['pake', 'hello', 'sdp', 'ice', 'relay-on'] as const;
const PREFIX = 'bloop1:';
const Z = 0x80;

/** Packs messages into one string: `bloop1:` then base64url of [kind|flags, length, bytes]... */
export function encodeBundle(msgs: Relay[]): string {
  const parts: number[] = [];
  for (const m of msgs) {
    const body =
      m.k === 'pake' ? unb64(m.m) : Uint8Array.from([...unb64(m.box.iv), ...unb64(m.box.ct)]);
    parts.push(KINDS.indexOf(m.k) | (m.k !== 'pake' && m.z ? Z : 0));
    for (let n = body.length; ; n >>= 7) {
      parts.push((n & 0x7f) | (n > 0x7f ? 0x80 : 0));
      if (n <= 0x7f) break;
    }
    for (const b of body) parts.push(b);
  }
  return PREFIX + toUrl(b64(Uint8Array.from(parts)));
}

/** Throws on anything that isn't a well-formed bundle. */
export function decodeBundle(text: string): Relay[] {
  const t = text.trim();
  if (!t.startsWith(PREFIX)) throw new Error('not a Bloop pairing code');
  let bytes: Uint8Array;
  try {
    bytes = unb64(fromUrl(t.slice(PREFIX.length)));
  } catch {
    throw new Error('not a Bloop pairing code');
  }
  const out: Relay[] = [];
  for (let i = 0; i < bytes.length;) {
    const k = KINDS[bytes[i] & 0x0f];
    const z = bytes[i] & Z ? (1 as const) : undefined;
    i++;
    let len = 0;
    for (let shift = 0; ; shift += 7) {
      if (i >= bytes.length || shift > 21) throw new Error('truncated pairing code');
      const b = bytes[i++];
      len |= (b & 0x7f) << shift;
      if (!(b & 0x80)) break;
    }
    if (!k || i + len > bytes.length) throw new Error('truncated pairing code');
    const body = bytes.slice(i, i + len);
    i += len;
    if (k === 'pake') out.push({ k, m: b64(body) });
    else if (body.length < 12) throw new Error('truncated pairing code');
    else out.push({ k, box: { iv: b64(body.slice(0, 12)), ct: b64(body.slice(12)) }, z });
  }
  return out;
}
