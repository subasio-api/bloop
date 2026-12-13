import { DATA_OVERHEAD } from '../lib/appCrypto.ts';
import { RELAY_CHUNK, RelayChannel } from '../lib/relayChannel.ts';
import { relayRoute, routeOf } from '../lib/route.ts';
import { chunkSize } from '../lib/transfer.ts';
import { patchPeer } from '../store.ts';
import { cipher } from '../transfer/cipher.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import { Direct, restartWait } from './direct.ts';
import { Link, type RouteName } from './link.ts';
import { selectedPair } from './pair.ts';
import type { PeerHost } from './peerHost.ts';
import type { PeerKeys } from './peerKeys.ts';

/** Sending waits once this much is queued on the data channel… */
export const HIGH_WATER = 4 * 1024 * 1024;
/** …until it has drained to this. */
const LOW_WATER = 1024 * 1024;

/** What the routes need from their peer. */
export interface RouteHooks {
  closed(): boolean;
  /** Has the other device proved who it is? */
  connected(): boolean;
  /** A sealed control message arrived, on either route. */
  onCtrl(wire: string): void;
  /** A sealed data frame arrived, on either route. */
  onData(raw: ArrayBuffer): void;
  /** Offline the hello goes out once the direct link exists. */
  sayHi(): void;
  sendSdp(pc: RTCPeerConnection): Promise<void>;
  sendCandidate(c: RTCIceCandidate): void;
  /** Hands the new direct link any candidates that came before it. */
  flushIce(direct: Direct): Promise<void>;
  /** The connection can't go on. */
  gone(retry?: boolean): void;
  note(event: string): void;
}

/**
 * The routes to one device: two channels (control and data) through the room server's relay, every
 * frame sealed first, and the same two over a direct WebRTC link once there is one. `link` picks.
 */
export class Routes {
  readonly link: Link;
  /** Called when the route changes, so nothing keeps waiting on the old one. */
  readonly rerouted = new Set<() => void>();
  private onClose = new Set<() => void>();
  private webrtc?: Direct;
  private relayCh: RelayChannel[] = [];
  private pair?: string;
  /** The direct path was lost for good, so the relay is all there is: shown as a slow route. */
  private directFailed = false;
  private timers: ReturnType<typeof setTimeout>[] = [];
  /** New direct links made after one was lost for good. */
  private redials = 0;

  constructor(
    private readonly host: PeerHost,
    private readonly peerId: string,
    private readonly keys: PeerKeys,
    private readonly initiator: boolean,
    private readonly hooks: RouteHooks,
  ) {
    this.link = new Link(
      () => this.canRelay(),
      (route) => this.onRoute(route),
    );
  }

  /** The direct link, if one was made and is not closed (a closed one is replaced by the next offer). */
  get current() {
    return this.webrtc?.isClosed ? undefined : this.webrtc;
  }

  /** A direct link that is working now. */
  get direct() {
    return this.link.route === 'direct';
  }

  /** Is a relayed connection possible? Not offline, nor when signaling has no relay (Nostr). */
  canRelay() {
    return !this.host.offline && this.host.relayFramesTo(this.peerId);
  }

  async makeDirect() {
    const iceServers = await this.host.iceServers;
    if (this.hooks.closed()) throw new Error('closed');
    const direct = (this.webrtc = new Direct(
      iceServers,
      {
        offers: this.initiator,
        sendSdp: (pc) => this.hooks.sendSdp(pc),
        sendCandidate: (c) => this.hooks.sendCandidate(c),
        onUp: (pipes) => !this.hooks.closed() && this.link.setDirect(pipes),
        onDown: (lost) => this.onDirectDown(lost),
        onCtrl: (wire) => this.hooks.onCtrl(wire),
        onData: (bytes) => this.hooks.onData(bytes),
        note: (e) => this.hooks.note(e),
      },
      !this.host.offline,
    ));
    // Offline there is no relay: the hello waits in the link until the channels open.
    if (this.host.offline) this.hooks.sayHi();
    await this.hooks.flushIce(direct);
    return direct;
  }

  /** The same two channels through the room server, every frame sealed before it leaves. */
  openRelay() {
    const put = (f: Uint8Array) => this.host.signalFrame(this.peerId, f);
    const backlog = () => this.host.frameBacklog(this.peerId);
    const key = () => this.keys.room!;
    const ctrl = new RelayChannel(0, put, key, backlog, cipher.sealRelay);
    const data = new RelayChannel(1, put, key, backlog, cipher.sealRelay);
    data.bufferedAmountLowThreshold = LOW_WATER;
    this.relayCh = [ctrl, data];
    ctrl.onmessage = (e) => this.hooks.onCtrl(e.data);
    data.onmessage = (e) => this.hooks.onData(e.data);
    this.link.setRelay({ ctrl, data });
  }

  /** An incoming relay frame: ciphertext in, the right channel's message out. Tampered frames are dropped. */
  async receiveFrame(frame: Uint8Array) {
    const key = this.keys.room;
    if (!key || !this.canRelay()) return;
    const f = await cipher.openRelay(key, frame).catch(() => null);
    if (!f) return;
    this.relayCh[f.ch]?.receive(f.bytes);
  }

  /** The session moved: show the new route, and let transfers start again on it. */
  private onRoute(route: RouteName | undefined) {
    this.hooks.note(`route: ${route ?? 'none'}`);
    for (const f of [...this.rerouted]) f();
    if (route === 'direct') {
      this.directFailed = false;
      void this.updateVia();
    } else if (route === 'relay') patchPeer(this.peerId, { via: relayRoute(this.directFailed) });
  }

  /** No direct path, for now or for good. Without the relay to fall back on, that ends the connection. */
  private onDirectDown(lost: boolean) {
    if (this.hooks.closed()) return;
    const failed = lost || this.webrtc?.pc.connectionState === 'failed';
    if (failed && this.link.route === 'relay' && !this.directFailed) {
      // No direct path opened (or it is gone for good) and the relay carries on: say the route is slow.
      this.directFailed = true;
      patchPeer(this.peerId, { via: relayRoute(true) });
    }
    if (this.link.hasRelay && this.host.here(this.peerId)) {
      if (lost) this.redial();
      return;
    }
    const pc = this.webrtc!.pc;
    if (!lost && pc.connectionState === 'disconnected') {
      this.timers.push(
        setTimeout(() => pc.connectionState !== 'connected' && this.hooks.gone(), 8000),
      );
      return;
    }
    this.hooks.gone();
  }

  /**
   * The direct link is gone for good but the relay carries on: the offering side makes a new one
   * later (and again, less and less often), so the session moves back to direct when it can.
   */
  private redial() {
    if (!this.initiator || this.host.offline || !hasWebRtc()) return;
    this.timers.push(
      setTimeout(() => {
        if (this.hooks.closed() || this.direct || this.current) return;
        this.hooks.note('looking for a direct path again');
        void this.makeDirect()
          .then((d) => d.offer())
          .catch((e) => this.hooks.note(`no direct link: ${String(e)}`));
      }, restartWait(this.redials++)),
    );
  }

  private async updateVia() {
    const pair = await selectedPair(this.webrtc!.pc);
    if (pair) this.pair = `${pair.local} to ${pair.remote}`;
    this.hooks.note(`selected pair ${this.pair ?? 'unknown'}`);
    const via = pair ? routeOf(pair.local, pair.remote) : undefined;
    if (this.direct) patchPeer(this.peerId, { via });
  }

  /** The biggest piece of a file the route in use carries in one message. */
  chunkSize() {
    const direct = chunkSize(this.webrtc?.pc.sctp?.maxMessageSize);
    return (this.link.route === 'relay' ? RELAY_CHUNK : direct) - DATA_OVERHEAD;
  }

  /** Resolves once the data channel has room again; rejects if the connection closed meanwhile. */
  drained(): Promise<void> {
    return new Promise((resolve, reject) => {
      const ch = this.link.data;
      if (!ch) return resolve();
      // The relay shares one socket with everyone else, which fills and empties without a word.
      const look = setInterval(() => ch.bufferedAmount <= LOW_WATER && done(), 50);
      const done = () => {
        clearInterval(look);
        ch.removeEventListener('bufferedamountlow', done);
        ch.removeEventListener('close', done);
        this.rerouted.delete(done);
        this.onClose.delete(done);
        if (this.hooks.closed()) reject(new Error('closed'));
        else resolve();
      };
      ch.addEventListener('bufferedamountlow', done);
      ch.addEventListener('close', done);
      this.rerouted.add(done);
      this.onClose.add(done);
    });
  }

  cutDirect() {
    this.webrtc?.close();
    this.link.setDirect(undefined);
  }

  /** For "Copy debug info". */
  report() {
    const pc = this.webrtc?.pc;
    return {
      pc: pc && {
        connection: pc.connectionState,
        ice: pc.iceConnectionState,
        gathering: pc.iceGatheringState,
        dtls: pc.sctp?.transport.state ?? 'none',
      },
      pair: this.pair,
      relay:
        this.link.route === 'relay'
          ? 'in use'
          : this.link.hasRelay
            ? 'standing by'
            : 'not started',
    };
  }

  /** The peer closed: end pending drains, timers and every channel. */
  close() {
    for (const f of [...this.onClose]) f();
    this.timers.forEach(clearTimeout);
    this.relayCh.forEach((c) => c.close());
    this.webrtc?.close();
    this.host.frames?.forget(this.peerId);
  }
}
