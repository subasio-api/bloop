// One saved computer and the direct channel kept open to it. Kept apart from
// the engine's loader so the reconnect rules can be checked with stubs.
import type { Engine, Channel } from "./engine/phone.js";

/** `seen`: when this computer last answered or finished a transfer, in ms.
    Entries saved before it existed have none. */
export type Device = { id: string; name: string; route: string; seen?: number };

const STUN = "stun:stun.cloudflare.com:3478";
/** One saved computer, with a direct channel kept open while Bloop is on screen. */
export class Line {
  private pc?: RTCPeerConnection;
  private channel?: Channel;
  private timer = 0;
  private wait = 300;
  private ended = false;
  constructor(
    private engine: Engine,
    readonly device: Device,
    private changed: () => void,
    private seen: () => void = () => {},
  ) {
    void this.open();
  }
  /** "Personal relay" is one of the owner's own relays: fast, unlike a
      shared public one ("Relay"). */
  state: "Looking" | "Direct" | "Personal relay" | "Relay" | "Away" =
    "Looking";
  private set(state: Line["state"]) {
    this.state = state;
    this.changed();
  }
  /** Which relay the engine last reached this computer through. An engine
      without `via` (or one that never said) reads as the public relay. */
  private relayed(kind?: unknown): "Personal relay" | "Relay" {
    const engine = this.engine as unknown as { via?(id: string): string };
    const said =
      typeof kind === "string"
        ? kind
        : typeof engine.via === "function"
          ? engine.via(this.device.id)
          : "";
    return said === "Personal relay" ? "Personal relay" : "Relay";
  }
  async open() {
    clearTimeout(this.timer);
    if (this.ended || this.pc || document.hidden) return;
    const pc = new RTCPeerConnection({ iceServers: [{ urls: STUN }] });
    this.pc = pc;
    // Everything arrives, in any order. See `Link::next` in the engine.
    const line = pc.createDataChannel("bloop", { ordered: false });
    line.binaryType = "arraybuffer";
    const drop = () => this.drop(pc);
    line.onclose = drop;
    pc.onconnectionstatechange = () => {
      if (["failed", "closed", "disconnected"].includes(pc.connectionState))
        drop();
    };
    line.onmessage = ({ data }) => this.channel?.received(new Uint8Array(data));
    line.onopen = () => {
      if (this.pc !== pc) return;
      this.wait = 300;
      this.channel = this.engine.channel(
        this.device.id,
        (packet: Uint8Array<ArrayBuffer>) => {
          if (line.readyState === "open" && line.bufferedAmount < 1 << 20)
            line.send(packet);
        },
      );
      this.seen();
      this.set("Direct");
    };
    try {
      const ready = gathered(pc);
      await pc.setLocalDescription(await pc.createOffer());
      await ready;
      const sdp = await this.engine.details(
        this.device.route,
        pc.localDescription!.sdp,
      );
      if (this.pc !== pc) return;
      this.seen();
      if (this.state !== "Direct") this.set(this.relayed());
      await pc.setRemoteDescription({ type: "answer", sdp });
      // Some networks keep devices apart. The relay still works then.
      setTimeout(() => line.readyState === "connecting" && drop(), 15000);
    } catch {
      if (this.pc !== pc) return;
      const there = await this.engine
        .reach(this.device.route)
        .then((kind: unknown) => ({ kind }))
        .catch(() => undefined);
      if (this.pc === pc) {
        if (there) this.seen();
        drop();
        this.set(there ? this.relayed(there.kind ?? "") : "Away");
      }
    }
  }
  private drop(pc: RTCPeerConnection) {
    if (this.pc !== pc) return;
    this.pc = undefined;
    this.channel?.free();
    this.channel = undefined;
    pc.close();
    if (this.state === "Direct") this.set("Looking");
    if (this.ended) return;
    this.timer = window.setTimeout(() => void this.open(), this.wait);
    this.wait = Math.min(this.wait * 3, 30000);
  }
  /** The connection under an open direct channel. A call adds a voice to it. */
  wire(): RTCPeerConnection | undefined {
    return this.channel ? this.pc : undefined;
  }
  /** Back on screen, or the person asked. */
  wake() {
    this.wait = 300;
    void this.open();
  }
  /** Drops an open direct channel so it reconnects. False if none was open. */
  cut() {
    if (!this.pc || !this.channel) return false;
    this.drop(this.pc);
    return true;
  }
  end() {
    this.ended = true;
    clearTimeout(this.timer);
    if (this.pc) this.drop(this.pc);
  }
}
/** Wait until our addresses are known, or most of them. */
function gathered(pc: RTCPeerConnection) {
  return new Promise<void>((done) => {
    pc.onicegatheringstatechange = () =>
      pc.iceGatheringState === "complete" && done();
    pc.onicecandidate = ({ candidate }) =>
      candidate?.type === "srflx" && setTimeout(done, 200);
    setTimeout(done, 1500);
  });
}
