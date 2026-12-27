// The real engine with the real encrypted store, for web/e2e/phone-engine.spec.ts
// only. Two browsers each open this page, and the check carries the packets of
// the direct channel between them, so no relay and no socket is needed. Not
// part of the app: boot.tsx is.
import init, { Engine, Mail, type Channel } from "./engine/phone.js";
import { Messages } from "./messages";

let engine: Engine | undefined;
let mail: Mail | undefined;
let store: Messages | undefined;
let channel: Channel | undefined;
const w = window as unknown as {
  __phone: unknown;
  __packet(text: string): void;
};
w.__phone = {
  /** Starts with this identity, and answers with the phone's own id. */
  async start(identity: number[]) {
    await init();
    store ??= await Messages.open();
    mail ??= Mail.open(store, await store.lines());
    engine = await Engine.start_with(
      new Uint8Array(identity),
      () => true,
      () => Promise.reject(new Error("No files here")),
      false,
      mail.share(),
    );
    return engine.code().split("@")[0];
  },
  /** Stops like a closed page: only what the browser kept is left. */
  async stop() {
    channel?.free();
    await engine?.close();
    await store?.close();
    engine = mail = store = channel = undefined;
  },
  link(id: string, friend: boolean) {
    engine!.saved([id]);
    mail!.friends(friend ? [id] : []);
    channel = engine!.channel(id, (packet: Uint8Array) =>
      w.__packet(btoa(String.fromCharCode(...packet))),
    );
  },
  received(text: string) {
    channel?.received(Uint8Array.from(atob(text), (c) => c.charCodeAt(0)));
  },
  write: (id: string, text: string, re?: string) =>
    store!.write(id, { text, re }),
  async say(id: string, sizes: number[]) {
    const s = store!.speak(id, false);
    // The first bytes say what kind of sound it is.
    let first = true;
    for (const n of sizes) {
      const bytes = new Uint8Array(n).fill(7);
      if (first) bytes.set([0x1a, 0x45, 0xdf, 0xa3]);
      first = false;
      await s.add(bytes, n);
    }
    await s.end(3000);
  },
  sound: async (id: string, mine: boolean, note: string) => {
    const blob = await store!.sound(id, mine, note);
    return { size: blob.size, type: blob.type };
  },
  hand: (id: string) => engine!.hand_over(id),
  wake: (id: string) =>
    engine!.wake_me(
      id,
      "https://web.push.apple.com/x",
      new Uint8Array(65).fill(4),
      new Uint8Array(32).fill(1),
    ),
  list: (id: string) => store!.list(id),
};
document.title = "ready";
