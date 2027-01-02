// The real engine with the real encrypted store, for web/e2e/phone-engine.spec.ts
// only. Two browsers each open this page, and the check carries the packets of
// the direct channel between them, so no relay and no socket is needed. Not
// part of the app: boot.tsx is.
import init, { Engine, Mail, type Channel } from "./engine/phone.js";
import type { Change } from "../ui/message-rules";
import { Messages } from "./messages";

let engine: Engine | undefined;
let mail: Mail | undefined;
let store: Messages | undefined;
let channel: Channel | undefined;
/** What the engine told the page, and what it wrote of files that came. */
const told: Record<string, unknown>[] = [];
const files = new Map<string, Uint8Array[]>();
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
      (text: string) => (told.push(JSON.parse(text)), true),
      async (id: string, _file: number, name: string) => {
        const parts: Uint8Array[] = [];
        files.set(`${id}/${name}`, parts);
        return {
          write: async (b: Uint8Array) => void parts.push(b.slice()),
          close: async () => {},
        };
      },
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
  link(id: string, friend: boolean, saved = true) {
    engine!.saved(saved ? [id] : []);
    mail!.friends(friend ? [id] : []);
    // As talk.ts does.
    store!.personal = () => friend;
    channel = engine!.channel(id, (packet: Uint8Array) =>
      w.__packet(btoa(String.fromCharCode(...packet))),
    );
  },
  received(text: string) {
    channel?.received(Uint8Array.from(atob(text), (c) => c.charCodeAt(0)));
  },
  write: (id: string, text: string, re?: string) =>
    store!.write(id, { text, re }),
  /** Puts a group here that somebody's signed list says. */
  join: (list: object) =>
    store!.commit(JSON.stringify({ do: "join", ...list })),
  groups: () => store!.groups(),
  leave: (key: string) => store!.leave(key),
  alter: (id: string, seq: number, change: Change) =>
    store!.alter(id, seq, change),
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
  send: (id: string, to: string, name: string, bytes: number[]) =>
    engine!.send(id, to, [new File([new Uint8Array(bytes)], name)], "For you"),
  /** A file of this many zeros, too large to hand over byte by byte. */
  sendZeros: (id: string, to: string, name: string, size: number) =>
    engine!.send(id, to, [new File([new Uint8Array(size)], name)], ""),
  sizes: () =>
    [...files.values()].map((f) => f.reduce((n, b) => n + b.length, 0)),
  accept: (id: string) => engine!.accept(id),
  told: () => told,
  files: () =>
    Object.fromEntries(
      [...files].map(([k, f]) => [k, f.flatMap((b) => [...b])]),
    ),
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
