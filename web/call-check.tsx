// A real call over the phone's real line, for web/e2e/call-engine.spec.ts only.
// The check passes the two descriptions of the channel to a real computer
// engine in another process; everything after that goes over the channel.
// Not part of the app: boot.tsx is.
import init, { Engine } from "./engine/phone.js";
import { PhoneCall } from "./call";
import { Line } from "./line";

let engine: Engine;
let line: Line;
let call: PhoneCall | undefined;
const states: string[] = [];
const w = window as unknown as {
  __phone: unknown;
  __details(sdp: string): Promise<string>;
};
const begin = (id: string, group?: string) => {
  states.length = 0;
  const changed = () => {
    const now = call?.why ?? call?.state;
    if (now && states.at(-1) !== now) states.push(now);
  };
  call = PhoneCall.start(engine, id, line.wire(), changed, undefined, group);
};
w.__phone = {
  async start(identity: number[]) {
    await init();
    engine = await Engine.start(
      new Uint8Array(identity),
      () => true,
      () => Promise.reject(new Error("No files here")),
    );
    return engine.code().split("@")[0];
  },
  /** The line as the app opens it, but for how the descriptions travel. */
  open(id: string) {
    engine.saved([id]);
    const by = {
      details: (_: string, sdp: string) => w.__details(sdp),
      channel: engine.channel.bind(engine),
      reach: () => Promise.reject(new Error("No relay here")),
    } as unknown as Engine;
    line = new Line(by, { id, name: "Studio", route: id }, () => {});
  },
  direct: () => line.state === "Direct",
  call: (id: string) => begin(id),
  /** Into the voice room of a group there. */
  enter: ([id, group]: string[]) => begin(id, group),
  inside: ([id, group]: string[]) => engine.in_room(id, group),
  /** The window they show: three of its points, and what it is called. */
  seen() {
    const g = call?.glass;
    if (!g?.drawn) return null;
    const at = (x: number, y: number) => [
      ...g.canvas.getContext("2d")!.getImageData(x, y, 1, 1).data,
    ];
    return { app: g.app, points: [at(0, 0), at(130, 70), at(199, 119)] };
  },
  mute: (on: boolean) => call!.mute(on),
  end: () => call!.end(),
  now: () => ({
    state: call?.state,
    why: call?.why,
    muted: call?.theyMuted,
    states,
  }),
  /** What the browser itself says about the sound that arrives. */
  async sound() {
    const all = [...(await line.wire()!.getStats()).values()];
    const heard = all.find(
      (s) => s.type === "inbound-rtp" && s.kind === "audio",
    );
    return {
      packets: heard?.packetsReceived ?? 0,
      energy: heard?.totalAudioEnergy ?? 0,
      samples: heard?.totalSamplesReceived ?? 0,
      made_up: heard?.concealedSamples ?? 0,
      codec: all.find((s) => s.id === heard?.codecId)?.mimeType,
      places: line.wire()!.getTransceivers().length,
    };
  },
};
document.title = "ready";
