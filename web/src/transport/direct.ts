/** The direct WebRTC link of one session: the connection, its two channels, and trying again. */
import type { Pipes } from './link.ts';

/**
 * While there is no direct path (the relay carries the session), the offering side looks again after
 * these waits, and then every 3 minutes for as long as the session lasts: a network that blocked
 * the direct path may stop doing so (another Wi-Fi, a VPN switched off).
 */
const RESTART_AFTER_MS = [8000, 20_000, 45_000, 90_000, 180_000];

/** The wait before the `tries`th look for a direct path. */
export const restartWait = (tries: number) => RESTART_AFTER_MS[Math.min(tries, RESTART_AFTER_MS.length - 1)];

export interface DirectHooks {
  /** This side makes the offer (and restarts ICE). */
  offers: boolean;
  /** Send our local description to the other side. */
  sendSdp(pc: RTCPeerConnection): Promise<void>;
  sendCandidate(c: RTCIceCandidate): void;
  /** The channels while the link is usable, `undefined` when it stops being. */
  onUp(pipes: Pipes | undefined): void;
  /** No path: `lost` means this connection can never come back. */
  onDown(lost: boolean): void;
  onCtrl(wire: string): void;
  onData(bytes: ArrayBuffer): void;
  note(event: string): void;
}

export class Direct {
  readonly pc: RTCPeerConnection;
  private ctrl: RTCDataChannel;
  private data: RTCDataChannel;
  private pipes: Pipes;
  private up = false;
  private closed = false;
  private tries = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private queued: RTCIceCandidateInit[] = [];

  constructor(
    iceServers: RTCIceServer[],
    private hooks: DirectHooks,
    /** Offline pairing has no way to trade a second round of descriptions. */
    private canRestart: boolean,
  ) {
    const pc = (this.pc = new RTCPeerConnection({ iceServers }));
    // Pre-agreed channels: no renegotiation, and file bytes never queue behind chat.
    this.ctrl = pc.createDataChannel('ctrl', { negotiated: true, id: 0 });
    this.data = pc.createDataChannel('data', { negotiated: true, id: 1 });
    this.data.binaryType = 'arraybuffer';
    this.data.bufferedAmountLowThreshold = 1024 * 1024;
    this.pipes = { ctrl: this.ctrl, data: this.data };
    pc.onicecandidate = (e) => e.candidate && hooks.sendCandidate(e.candidate);
    pc.oniceconnectionstatechange = () => hooks.note(`ice ${pc.iceConnectionState}`);
    pc.onicegatheringstatechange = () => hooks.note(`gathering ${pc.iceGatheringState}`);
    pc.onconnectionstatechange = () => {
      const s = pc.connectionState;
      hooks.note(`connection ${s}`);
      this.check();
      if (s === 'failed' || s === 'disconnected') hooks.onDown(false);
    };
    this.ctrl.onopen = this.data.onopen = () => this.check();
    this.ctrl.onclose = this.data.onclose = () => {
      if (this.closed) return;
      hooks.note('direct channel closed');
      this.close();
      hooks.onUp(undefined);
      hooks.onDown(true);
    };
    this.ctrl.onmessage = (e) => hooks.onCtrl(e.data);
    this.data.onmessage = (e) => hooks.onData(e.data);
    this.schedule();
  }

  private check() {
    const up =
      !this.closed &&
      this.pc.connectionState === 'connected' &&
      this.ctrl.readyState === 'open' &&
      this.data.readyState === 'open';
    if (up === this.up) return;
    this.up = up;
    if (up) {
      this.tries = 0;
      clearTimeout(this.timer);
      this.timer = undefined;
    } else this.schedule();
    this.hooks.onUp(up ? this.pipes : undefined);
  }

  /** Closed: a new link is needed for the next try. */
  get isClosed() {
    return this.closed;
  }

  /** Looks for a fresh path later, again and again, less and less often. */
  private schedule() {
    const wait = restartWait(this.tries);
    if (!this.hooks.offers || !this.canRestart || this.timer || this.closed) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (this.up || this.closed) return;
      this.tries++;
      void this.offer(true).catch((e) => this.hooks.note(`restart failed: ${String(e)}`));
      this.schedule();
    }, wait);
  }

  async offer(iceRestart = false) {
    await this.pc.setLocalDescription(await this.pc.createOffer({ iceRestart }));
    await this.hooks.sendSdp(this.pc);
  }

  /** The other side's description (answered if it is an offer). */
  async accept(description: RTCSessionDescriptionInit) {
    await this.pc.setRemoteDescription(description);
    if (description.type === 'offer') {
      await this.pc.setLocalDescription();
      await this.hooks.sendSdp(this.pc);
    }
    for (const c of this.queued.splice(0)) await this.addCandidate(c);
  }

  async addCandidate(c: RTCIceCandidateInit) {
    if (!this.pc.remoteDescription) this.queued.push(c);
    else await this.pc.addIceCandidate(c).catch(() => {});
  }

  close() {
    this.closed = true;
    this.up = false;
    clearTimeout(this.timer);
    this.pc.close();
  }
}
