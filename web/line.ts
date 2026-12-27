// One saved device and the direct channel kept open to it. Kept apart from
// the engine's loader so the reconnect rules can be checked with stubs.
import type { Engine, Channel } from "./engine/phone.js";

/** `seen`: when this device last answered or finished a transfer, in ms.
    Entries saved before it existed have none. `phone`: it said it is one;
    missing means a computer. */
export type Device = {
  id: string;
  name: string;
  route: string;
  seen?: number;
  phone?: boolean;
};

const STUN = "stun:stun.cloudflare.com:3478";
/** One saved device, with a direct channel kept open while Bloop is on screen. */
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
    /** Whether this side opens the channel. Of two phones only one does, so
        that they never open two at once. The other answers, and looks whether
        the first is there, which also wakes it. */
    private leads = true,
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
    if (!this.leads) return this.look();
    const pc = (this.pc = this.connection());
    // Everything arrives, in any order. See `Link::next` in the engine.
    const line = pc.createDataChannel("bloop", { ordered: false });
    this.carry(pc, line);
    const drop = () => this.drop(pc);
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
  /** A phone that leads asks for a channel. Answers with this end of it. */
  async answer(offer: string): Promise<string> {
    if (this.ended) throw new Error("Not here");
    // The other one lost what there was, or it would not ask.
    if (this.pc) this.drop(this.pc);
    clearTimeout(this.timer);
    const pc = (this.pc = this.connection());
    pc.ondatachannel = ({ channel }) => this.carry(pc, channel);
    try {
      const ready = gathered(pc);
      await pc.setRemoteDescription({ type: "offer", sdp: offer });
      await pc.setLocalDescription(await pc.createAnswer());
      await ready;
    } catch (e) {
      this.drop(pc);
      throw e;
    }
    this.seen();
    if (this.state !== "Direct") this.set(this.relayed());
    setTimeout(() => this.pc === pc && !this.channel && this.drop(pc), 20000);
    return pc.localDescription!.sdp;
  }
  /** Is it there? Asked by the side that waits to be called. */
  private async look() {
    const there = await this.engine
      .reach(this.device.route)
      .then((kind: unknown) => ({ kind }))
      .catch(() => undefined);
    if (this.ended || this.pc) return;
    if (there) this.seen();
    this.set(there ? this.relayed(there.kind ?? "") : "Away");
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.open(), this.wait);
    this.wait = Math.min(Math.max(this.wait * 3, 5000), 30000);
  }
  private connection() {
    const pc = new RTCPeerConnection({ iceServers: [{ urls: STUN }] });
    pc.onconnectionstatechange = () => {
      if (["failed", "closed", "disconnected"].includes(pc.connectionState))
        this.drop(pc);
    };
    return pc;
  }
  /** Give the engine a channel as soon as it is open. */
  private carry(pc: RTCPeerConnection, line: RTCDataChannel) {
    line.binaryType = "arraybuffer";
    line.onclose = () => this.drop(pc);
    line.onmessage = ({ data }) => this.channel?.received(new Uint8Array(data));
    const open = () => {
      if (this.pc !== pc || this.channel) return;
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
    line.onopen = open;
    // One that was made by the other side may be open already.
    if (line.readyState === "open") open();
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
  private heard = 0;
  /** The other phone just looked for this one. Only the side that opens the
      channel has something to do, and not more often than every 10 seconds. */
  here(now = Date.now()) {
    if (!this.leads || this.state === "Direct" || now - this.heard < 10000)
      return;
    this.heard = now;
    this.wake();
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
