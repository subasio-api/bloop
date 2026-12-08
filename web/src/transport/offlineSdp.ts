import { openRaw, sealRaw, type Box } from '../lib/crypto.ts';
import { deflate, inflate, packSdp, unpackSdp, type PackedSdp } from '../lib/offline.ts';

/**
 * Offline pairing's descriptions: every candidate inside, packed and compressed before they are
 * encrypted, so they fit in a QR code. Loaded only when pairing offline.
 */

const textEnc = new TextEncoder();

/** Offline there is no trickle ICE: wait until every candidate is in the local description. */
function gathered(pc: RTCPeerConnection, timeout = 4000): Promise<void> {
  return new Promise((resolve) => {
    if (pc.iceGatheringState === 'complete') return resolve();
    const done = () => {
      clearTimeout(timer);
      pc.removeEventListener('icegatheringstatechange', check);
      resolve();
    };
    const check = () => pc.iceGatheringState === 'complete' && done();
    const timer = setTimeout(done, timeout);
    pc.addEventListener('icegatheringstatechange', check);
  });
}

/** Our local description once gathering is done, sealed with the room key (read only then). */
export async function sealSdp(pc: RTCPeerConnection, key: () => CryptoKey): Promise<Box> {
  await gathered(pc);
  const packed = textEnc.encode(JSON.stringify(packSdp(pc.localDescription!)));
  return sealRaw(key(), await deflate(packed));
}

export async function openSdp(key: CryptoKey, box: Box) {
  const packed = JSON.parse(new TextDecoder().decode(await inflate(await openRaw(key, box))));
  return unpackSdp(packed as PackedSdp);
}
