// The real engine under the real Reach page, for web/e2e/reach-engine.spec.ts
// only. The check carries the packets of the direct channel to a real computer
// engine in another process. Not part of the app: boot.tsx is.
import { createRoot } from "react-dom/client";
import init, { Engine, type Channel } from "./engine/phone.js";
import type { Asker } from "./pulse";
import { PulseView } from "./pulse-view";
import "./app.css";

let engine: Engine;
let channel: Channel;
const w = window as unknown as {
  __phone: unknown;
  __packet(text: string): void;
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
  show(id: string) {
    engine.saved([id]);
    channel = engine.channel(id, (packet: Uint8Array) =>
      w.__packet(btoa(String.fromCharCode(...packet))),
    );
    createRoot(document.getElementById("root")!).render(
      <PulseView
        engine={() => engine as unknown as Asker}
        device={{ id, name: "Studio", route: id }}
        back={() => {}}
      />,
    );
  },
  received(text: string) {
    channel?.received(Uint8Array.from(atob(text), (c) => c.charCodeAt(0)));
  },
};
document.title = "ready";
