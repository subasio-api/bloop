import { describe, expect, it } from 'vitest';
import { b64 } from './crypto.ts';
import { decodeBundle, encodeBundle } from './bundle.ts';
import { deflate, inflate, packSdp, unpackSdp, type Relay } from './offline.ts';

const FP =
  '5A:1F:0C:99:AB:CD:EF:01:23:45:67:89:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:A0:B1:C2:D3';

// Shaped like what Chrome produces for a connection with only data channels.
const CHROME = `v=0
o=- 4611731400430051336 2 IN IP4 127.0.0.1
s=-
t=0 0
a=group:BUNDLE 0
a=extmap-allow-mixed
a=msid-semantic: WMS
m=application 9 UDP/DTLS/SCTP webrtc-datachannel
c=IN IP4 0.0.0.0
a=candidate:842163049 1 udp 1677729535 203.0.113.7 51234 typ srflx raddr 192.168.1.20 rport 51234 generation 0
a=candidate:1 1 udp 2113937151 192.168.1.20 51234 typ host generation 0
a=candidate:2 1 tcp 1518280447 192.168.1.20 9 typ host tcptype active generation 0
a=candidate:3 1 udp 2113937151 fe80::1ff:fe23:4567:890a 51235 typ host generation 0
a=ice-ufrag:abCd
a=ice-pwd:0123456789abcdefghijklmn
a=ice-options:trickle
a=fingerprint:sha-256 ${FP}
a=setup:actpass
a=mid:0
a=sctp-port:5000
a=max-message-size:262144
`.replace(/\n/g, '\r\n');

describe('SDP packing', () => {
  it('keeps what a data-channel connection needs and drops the rest', () => {
    const p = packSdp({ type: 'offer', sdp: CHROME });
    expect(p).toMatchObject({ y: 'o', u: 'abCd', p: '0123456789abcdefghijklmn', s: 'actpass' });
    expect(p.n).toBe(5000);
    expect(p.x).toBe(262144);
    // No TCP, no link-local IPv6; the host candidate sorts before the srflx one.
    expect(p.c).toHaveLength(2);
    expect(p.c[0]).toContain('typ host');
  });

  it('round-trips: unpacking gives an SDP that packs to the same thing', () => {
    const p = packSdp({ type: 'offer', sdp: CHROME });
    const d = unpackSdp(p);
    expect(d.type).toBe('offer');
    expect(d.sdp).toContain('m=application 9 UDP/DTLS/SCTP webrtc-datachannel');
    expect(d.sdp).toContain(`a=fingerprint:sha-256 ${FP}`);
    expect(d.sdp).toContain('a=candidate:1 1 udp 2113937151 192.168.1.20 51234 typ host');
    expect(packSdp(d)).toEqual(p);
  });

  it('keeps the answer role and unusual fingerprints', () => {
    const sdp = CHROME.replace('actpass', 'active').replace('sha-256', 'sha-512');
    const p = packSdp({ type: 'answer', sdp });
    const d = unpackSdp(p);
    expect(d.type).toBe('answer');
    expect(d.sdp).toContain('a=setup:active');
    expect(d.sdp).toContain('a=fingerprint:sha-512 ');
  });

  it('is far smaller than the original', () => {
    const json = JSON.stringify(packSdp({ type: 'offer', sdp: CHROME }));
    expect(json.length).toBeLessThan(CHROME.length / 2);
  });
});

describe('deflate', () => {
  it('round-trips bytes', async () => {
    const data = new TextEncoder().encode('hello hello hello hello '.repeat(40));
    const z = await deflate(data);
    expect(z.length).toBeLessThan(data.length / 4);
    expect(await inflate(z)).toEqual(data);
  });
});

describe('pairing bundles', () => {
  const box = { iv: b64(new Uint8Array(12).fill(7)), ct: b64(new Uint8Array(300).fill(9)) };
  const msgs: Relay[] = [
    { k: 'pake', m: b64(new Uint8Array(33).fill(3)) },
    { k: 'hello', box: { iv: box.iv, ct: b64(new Uint8Array(23).fill(1)) } },
    { k: 'sdp', box, z: 1 },
  ];

  it('round-trips every message', () => {
    const text = encodeBundle(msgs);
    expect(text.startsWith('bloop1:')).toBe(true);
    expect(text).toMatch(/^bloop1:[A-Za-z0-9_-]+$/);
    expect(decodeBundle(text)).toEqual([
      msgs[0],
      { ...msgs[1], z: undefined },
      { ...msgs[2], z: 1 },
    ]);
  });

  it('fits in a QR code with room to spare', () => {
    expect(encodeBundle(msgs).length).toBeLessThan(600);
  });

  it('rejects text that is not a bundle', () => {
    expect(() => decodeBundle('https://example.com')).toThrow();
    expect(() => decodeBundle('bloop1:')).not.toThrow();
    const text = encodeBundle(msgs);
    expect(() => decodeBundle(text.slice(0, -40))).toThrow();
  });
});
