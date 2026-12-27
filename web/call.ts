// A call from the phone to a computer. The voice is added to the WebRTC
// connection the two already have; what is said about the call goes through
// the engine. The browser removes the echo itself.
//
// No screen uses this yet (Bloop Interact is not finished), so the app never
// asks for the microphone for it.
import type { Engine, VoiceCall } from "./engine/phone.js";

export type CallState = "calling" | "ringing" | "talking" | "ended";
export type CallEnd =
  | "over"
  | "declined"
  | "no-answer"
  | "busy"
  | "not-allowed"
  | "off"
  | "away"
  | "lost"
  | "no-channel"
  | "no-microphone";

/** One plain sentence, and what to do. */
export function whyEnded(why: CallEnd, name: string): string {
  switch (why) {
    case "over":
      return "The call ended.";
    case "declined":
      return `${name} can’t talk right now. Try again later.`;
    case "no-answer":
      return `Nobody answered at ${name}. Try again later.`;
    case "busy":
      return `${name} is in another call. Try again later.`;
    case "not-allowed":
      return `${name} doesn’t take calls from this phone. Allow them there first.`;
    case "off":
      return `Calls are off on ${name}. Turn them on there first.`;
    case "away":
      return `${name} can’t be reached. Check that Bloop is open there.`;
    case "lost":
      return "The connection was lost. Call again.";
    case "no-channel":
      return `There is no direct connection to ${name}. Use the same Wi-Fi and try again.`;
    case "no-microphone":
      return "Bloop can’t use the microphone. Allow it in your phone’s settings.";
  }
}

type Say = { say: string; sdp?: string; on?: boolean; lost?: number };
/** What a call needs of the engine. */
export type Caller = Pick<Engine, "voice_call">;

export class PhoneCall {
  state: CallState = "calling";
  why?: CallEnd;
  muted = false;
  theyMuted = false;
  private said?: VoiceCall;
  private mic?: MediaStream;
  private place?: RTCRtpTransceiver;
  private sound?: HTMLAudioElement;
  private beat = 0;
  private constructor(
    private pc: RTCPeerConnection,
    private changed: () => void,
  ) {}
  /** Call from a tap: browsers play sound only after one. `pc` is the
      connection under the direct channel, `undefined` when there is none. */
  static start(
    engine: Caller,
    route: string,
    pc: RTCPeerConnection | undefined,
    changed: () => void,
  ): PhoneCall {
    const call = new PhoneCall(pc!, changed);
    if (pc) void call.begin(engine, route);
    else call.finish("no-channel");
    return call;
  }
  private async begin(engine: Caller, route: string) {
    // The microphone first: asking for it once somebody answered is too late.
    let mic: MediaStream;
    try {
      mic = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
        },
      });
    } catch {
      return this.finish("no-microphone");
    }
    // Hung up while the phone was asking.
    if (this.ended()) return mic.getTracks().forEach((t) => t.stop());
    this.mic = mic;
    this.mute(this.muted);
    // The phone took it away, or the headset is gone.
    mic.getAudioTracks()[0]?.addEventListener("ended", () => this.end());
    this.pc.addEventListener("connectionstatechange", this.watch);
    try {
      const said = await engine.voice_call(route, (text: string | null) =>
        this.hear(text === null ? undefined : (JSON.parse(text) as Say)),
      );
      if (this.ended()) return said.free();
      this.said = said;
    } catch (e) {
      this.finish((e as Error).message === "off" ? "off" : "away");
    }
  }
  private ended = () => this.state === "ended";
  private watch = () => {
    if (["failed", "closed"].includes(this.pc.connectionState))
      this.finish("lost");
  };
  private say = (what: Say) => this.said?.say(JSON.stringify(what));
  private hear(what?: Say) {
    if (this.ended()) return;
    switch (what?.say) {
      case undefined:
        return this.finish("lost");
      case "ringing":
        return this.show("ringing");
      case "accepted":
        return void this.offer().catch(() => this.finish("lost"));
      case "answer":
        return void this.pc
          .setRemoteDescription({ type: "answer", sdp: what.sdp! })
          .then(() => this.talk())
          .catch(() => this.finish("lost"));
      case "muted":
        this.theyMuted = !!what.on;
        return this.changed();
      case "declined":
        return this.finish("declined");
      case "busy":
        return this.finish("busy");
      case "refused":
        return this.finish("not-allowed");
      case "no-channel":
        return this.finish("no-channel");
      case "bye":
        return this.finish(this.state === "talking" ? "over" : "no-answer");
    }
  }
  /** Adds the voice to the connection. The place an earlier call left is used
      again, so that calls do not pile up in it. */
  private async offer() {
    const track = this.mic!.getAudioTracks()[0]!;
    const free = this.pc
      .getTransceivers()
      .find((t) => t.receiver.track.kind === "audio" && t.currentDirection !== "stopped");
    if (free) {
      free.direction = "sendrecv";
      await free.sender.replaceTrack(track);
    }
    this.place = free ?? this.pc.addTransceiver(track, { direction: "sendrecv" });
    await this.pc.setLocalDescription(await this.pc.createOffer());
    if (this.ended()) return;
    this.say({ say: "offer", sdp: this.pc.localDescription!.sdp });
  }
  private talk() {
    if (this.ended()) return;
    this.sound = new Audio();
    this.sound.srcObject = new MediaStream([this.place!.receiver.track]);
    void this.sound.play().catch(() => {});
    // The computer takes silence for a lost line.
    this.beat = window.setInterval(() => this.say({ say: "heard", lost: 0 }), 1000);
    if (this.muted) this.say({ say: "muted", on: true });
    this.show("talking");
  }
  private show(state: CallState) {
    this.state = state;
    this.changed();
  }
  /** The microphone stays open but gives only silence. */
  mute(on: boolean) {
    this.muted = on;
    this.mic?.getAudioTracks().forEach((t) => (t.enabled = !on));
    if (this.state === "talking") this.say({ say: "muted", on });
    this.changed();
  }
  /** Hangs up, or stops calling. */
  end() {
    if (!this.ended()) this.finish("over");
  }
  /** Lets go of the microphone and the speaker, whatever happened. */
  private finish(why: CallEnd) {
    if (this.ended()) return;
    this.why = why;
    clearInterval(this.beat);
    this.mic?.getTracks().forEach((t) => t.stop());
    this.pc?.removeEventListener("connectionstatechange", this.watch);
    if (this.place && this.place.currentDirection !== "stopped") {
      this.place.direction = "inactive";
      void this.place.sender.replaceTrack(null).catch(() => {});
    }
    // An offer nobody answered must not stay in the way of the next one.
    if (this.pc?.signalingState === "have-local-offer")
      void this.pc.setLocalDescription({ type: "rollback" }).catch(() => {});
    if (this.sound) this.sound.srcObject = null;
    if (this.said) {
      if (why === "over") this.say({ say: "bye" });
      this.said.free();
      this.said = undefined;
    }
    this.show("ended");
  }
}
