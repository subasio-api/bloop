import { b64, open, openRaw, seal, sealRaw, unb64, type Box } from '../lib/crypto.ts';
import {
  deflate,
  inflate,
  packSdp,
  unpackSdp,
  type PackedSdp,
  type Relay,
} from '../lib/offline.ts';
import { startPake } from '../lib/pake.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import { candidateKind } from './connectionLog.ts';
import type { Direct } from './direct.ts';
import type { PeerHost } from './peerHost.ts';
import type { PeerKeys } from './peerKeys.ts';

const textEnc = new TextEncoder();

/** What the handshake needs from its peer. */
export interface HandshakeHooks {
  /** The other device knows the room code too. */
  onHello(): unknown;
  wrongCode(): unknown;
  /** The direct link, if one was made. */
  current(): Direct | undefined;
  makeDirect(): Promise<Direct>;
  note(event: string): void;
}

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

async function openSdp(key: CryptoKey, box: Box) {
  const packed = JSON.parse(new TextDecoder().decode(await inflate(await openRaw(key, box))));
  return unpackSdp(packed as PackedSdp);
}

/**
 * The messages two devices swap through the room server before they can talk: the PAKE (which
 * proves both know the room code), a sealed hello, then sealed descriptions and candidates for a
 * direct link. Offline the same messages travel as codes instead.
 */
export class Handshake {
  pakeDone = false;
  /** Candidate types, for "Copy debug info". */
  readonly localKinds: string[] = [];
  readonly remoteKinds: string[] = [];
  private pake?: Awaited<ReturnType<typeof startPake>>;
  /** Offline: messages waiting to be shown to the other device as a code. */
  private outbound: Relay[] = [];
  /** The other side's candidates that arrived before there was a connection to give them to. */
  private iceQueue: RTCIceCandidateInit[] = [];

  constructor(
    private readonly host: PeerHost,
    private readonly peerId: string,
    private readonly keys: PeerKeys,
    private readonly initiator: boolean,
    private readonly hooks: HandshakeHooks,
  ) {}

  /** Sends our PAKE message. */
  async begin() {
    const pair = this.host.offline ? 'offline' : [this.host.myId, this.peerId].sort().join(':');
    const { password, nameplate } = this.host.code;
    this.pake = await startPake(password, `bloop/v1/${nameplate}/${pair}`);
    this.relay({ k: 'pake', m: b64(this.pake.message()) });
  }

  /** Offline: the messages for the next code. */
  takeOut(): Relay[] {
    return this.outbound.splice(0);
  }

  private relay(data: Relay) {
    if (this.host.offline) this.outbound.push(data);
    else this.host.signal({ t: 'relay', to: this.peerId, data });
  }

  /** Sends our local description. Offline it carries every candidate, compressed before it is encrypted. */
  async sendSdp(pc: RTCPeerConnection) {
    if (!this.host.offline) {
      this.relay({ k: 'sdp', box: await seal(this.keys.room!, pc.localDescription) });
      return;
    }
    await gathered(pc);
    const packed = textEnc.encode(JSON.stringify(packSdp(pc.localDescription!)));
    this.relay({ k: 'sdp', z: 1, box: await sealRaw(this.keys.room!, await deflate(packed)) });
  }

  /** One of our candidates. Offline the candidates travel inside the description. */
  sendCandidate(c: RTCIceCandidate) {
    this.localKinds.push(candidateKind(c.candidate));
    if (this.host.offline) return;
    void seal(this.keys.room!, c.toJSON()).then((box) => this.relay({ k: 'ice', box }));
  }

  /** Hands the direct link any candidates that came before it. */
  async flushIce(direct: Direct) {
    for (const c of this.iceQueue.splice(0)) await direct.addCandidate(c);
  }

  async onRelay(d: Relay) {
    if (d.k === 'pake') {
      const pakeKey = new Uint8Array(this.pake!.finish(unb64(d.m)));
      this.pake!.free();
      this.pakeDone = true;
      this.hooks.note('key exchange done');
      const key = await this.keys.fromPake(pakeKey);
      this.relay({ k: 'hello', box: await seal(key, 'bloop') });
      // No round trip to wait for offline: the offer travels in the same code as our PAKE message.
      if (this.host.offline && this.initiator) await (await this.hooks.makeDirect()).offer();
      return;
    }
    const key = this.keys.room;
    if (!key) return;
    if (d.k === 'hello') {
      // The only check that counts as a wrong code: later boxes may be stale leftovers from a restart.
      if (
        !(await open(key, d.box).then(
          () => true,
          () => false,
        ))
      )
        return this.hooks.wrongCode();
      return this.hooks.onHello();
    }
    const value = await (
      d.k === 'sdp' && d.z
        ? (openSdp(key, d.box) as Promise<RTCSessionDescriptionInit & RTCIceCandidateInit>)
        : open<RTCSessionDescriptionInit & RTCIceCandidateInit>(key, d.box)
    ).catch(() => null);
    if (!value || !hasWebRtc()) return;
    if (d.k === 'sdp') {
      this.hooks.note(`got ${value.type}`);
      await (this.hooks.current() ?? (await this.hooks.makeDirect())).accept(value);
    } else if (value.candidate) {
      this.remoteKinds.push(candidateKind(value.candidate));
      const direct = this.hooks.current();
      if (direct) await direct.addCandidate(value);
      else this.iceQueue.push(value);
    }
  }
}
