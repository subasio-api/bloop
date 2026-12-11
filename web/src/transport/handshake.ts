import { b64, open, seal, unb64 } from '../lib/crypto.ts';
import type { Relay } from '../lib/offline.ts';
import { startPake } from '../lib/pake.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import { candidateKind } from './connectionLog.ts';
import type { Direct } from './direct.ts';
import type { RelayCard } from './iroh/irohRelays.ts';
import type { PeerHost } from './peerHost.ts';
import type { PeerKeys } from './peerKeys.ts';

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
    // A room's secret when it has one: every device in it has the secret (from the link, or from the
    // host for a spoken code), and the words can change after wrong codes while it stays the same.
    const { password, nameplate, secret } = this.host.code;
    this.pake = await startPake(secret ?? password, `bloop/v1/${nameplate}/${pair}`);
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
    const { sealSdp } = await import('./offlineSdp.ts');
    this.relay({ k: 'sdp', z: 1, box: await sealSdp(pc, () => this.keys.room!) });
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
      // Where we listen on the iroh relay, should the Worker not relay between us (item 70).
      const card = this.host.frames?.card;
      if (card && !this.host.offline) this.relay({ k: 'card', box: await seal(key, card) });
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
    if (d.k === 'card') {
      const card = await open<RelayCard>(key, d.box).catch(() => null);
      if (card && typeof card.id === 'string' && typeof card.url === 'string')
        this.host.frames?.meet(this.peerId, card);
      return;
    }
    const value = await (
      d.k === 'sdp' && d.z
        ? (import('./offlineSdp.ts').then((m) => m.openSdp(key, d.box)) as Promise<
            RTCSessionDescriptionInit & RTCIceCandidateInit
          >)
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
