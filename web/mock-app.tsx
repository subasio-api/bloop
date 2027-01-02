import { RELAY_KEY } from "./keys";
import { createRoot } from "react-dom/client";
import { forget, limitMemory, store, type Opener } from "./bloop";
import { limitHomeWait } from "./home";
import { Shell } from "./main";
import { Line } from "./line";
import type { Talk } from "./talk";

// There is no real channel here. A call gets one that leads nowhere.
Line.prototype.wire = () =>
  mock.call.channel ? new RTCPeerConnection() : undefined;

// The real phone screens on a stand-in engine, for the offline browser
// checks only. Nothing here keys, stores or sends anything. The page lets the
// check push a transfer change in, and records what the screens asked of the
// engine. Not part of the app: boot.tsx is.
type Mock = {
  /** Answers what the page told the engine: for a reply or quick note from a
      computer, whether it was kept. */
  push(change: object): boolean | void;
  asked: string[];
  /** Ids the screens gave each send, so a check can answer for them. */
  sent: string[];
  /** What each send handed the engine: where, which files, and the note. */
  sends: { route: string; names: string[]; message: string }[];
  /** Hands a received file to the app's own receive store, as the real engine
      does while receiving, so the screens' Save has something to save. */
  receive(id: string, name: string, text: string): Promise<void>;
  /** Writes pieces of these sizes into the receive store for file `file` of a
      transfer, as the engine does. Answers how it ended: "closed", or the
      refusal as "name: message", the way the engine would see it. */
  fill(
    id: string,
    file: number,
    name: string,
    pieces: number[],
  ): Promise<string>;
  /** Lowers the memory cap of the receive store, so a check need not move
      hundreds of megabytes to reach it. */
  limit(bytes: number): void;
  /** Empties the receive store for a transfer, as if the phone had cleared the
      files since, so the screens' Save finds nothing to save. */
  lose(id: string): void;
  /** Each code the Pair screen redeemed, with the phone name it offered. */
  pairs: { code: string; name: string }[];
  /** Answers the pending pairing: a computer, or an error message. */
  answer(reply: object | string): void;
  /** The names codes were shown with, how many codes ended, and what happens
      to the last one: a device typed it, or why it ended. */
  shows: string[];
  hidden: number;
  joined(who: object | string): void;
  /** Each reply the screens handed the engine: where, about what, and the text. */
  replies: { route: string; re: string; text: string }[];
  /** Each quick note the screens handed the engine: where, and the text. */
  notes: { route: string; text: string }[];
  /** When set, the next replies fail with this reason, as the engine's would. */
  refuse: string;
  /** The home the first engine reports, and whether its relay is connected.
      "public" by default, which never moves. */
  home: string;
  connected: boolean;
  /** Each engine the page opened: true when it asked for the public relays
      because the own relay dropped. */
  opens: boolean[];
  /** How many engines the page closed. */
  closed: number;
  /** When set, the next move fails to start an engine. */
  failOpen: boolean;
  /** How many engines the page started to try the own relay again. */
  agains: number;
  /** Whether such an engine settles on the own relay ("own") or not. */
  ownBack: boolean;
  /** Shortens the wait before a phone on the public relays tries its own
      relay again, so a check need not wait a minute. */
  retryAfter(ms: number): void;
  /** The personal relay kept in storage when each engine started (as the
      real loader hands it to the engine), in the order they started. */
  relays: string[];
  /** When set, the engine refuses any relay address with this reason, as the
      real one refuses a shared public relay. */
  refuseRelay: string;
  /** Bloop Message as the page opened it; nothing while it is off. */
  talk?: Talk;
  /** Whether the computers can be reached at all. */
  there: boolean;
  /** When set, a computer that is there takes no messages, for this reason. */
  stuck: string;
  /** Whether computers agree to ring this phone. */
  rings: boolean;
  /** The messages taken to a computer, as the engine read them. */
  taken: { item: Record<string, unknown>; bytes: number }[];
  /** What computers were told about ringing this phone. */
  woken: { route: string; endpoint: string; sizes: number[] }[];
  /** Hands the page a message from a computer, as the engine does. */
  arrive(what: object, bytes?: number[]): Promise<void>;
  /** The call the page made and the window it looks at, over either. Both are
      stand-ins: `hear` is what the computer says, `page` a message to draw. */
  call: {
    /** Whether there is a direct channel, as a call needs. */
    channel: boolean;
    said: Record<string, unknown>[];
    window: Record<string, unknown>[];
    freed: number;
    /** The group whose voice room every computer is in. */
    room?: string;
    hear(what: object | null): void;
    page(bytes: number[]): void;
    /** Why no window is shown over Reach, if it is not. */
    refuse: string;
  };
  /** What the page asked of a computer over Reach, and how that goes: its
      answers by the name of the ask. `hello` stays open and can say more. */
  reach: {
    asks: Record<string, unknown>[];
    ends: number;
    answers: Record<
      string,
      object | ((ask: Record<string, unknown>) => object) | undefined
    >;
    how: string;
    /** How many outputs the page follows now, and the most it ever did at once. */
    follows: number;
    most: number;
    /** The connection breaks, though nobody hung up. */
    drop(): void;
    /** Hands every open answer of this kind to the page. */
    say(ask: string, answer: object): void;
  };
};
const listening = new Map<string, (text: string) => boolean>();
let hangUp: (() => void)[] = [];
let leave = () => {};
const mock: Mock = {
  call: {
    channel: false,
    said: [],
    window: [],
    freed: 0,
    hear: () => {},
    page: () => {},
    refuse: "",
  },
  reach: {
    asks: [],
    ends: 0,
    answers: {},
    how: "away",
    follows: 0,
    most: 0,
    drop: () => {
      for (const f of hangUp.splice(0)) f();
      listening.clear();
    },
    say: (ask, answer) => void listening.get(ask)?.(JSON.stringify(answer)),
  },
  push: () => {},
  asked: [],
  sent: [],
  sends: [],
  pairs: [],
  answer: () => {},
  shows: [],
  hidden: 0,
  joined: () => {},
  replies: [],
  notes: [],
  refuse: "",
  home: "public",
  connected: true,
  opens: [],
  closed: 0,
  failOpen: false,
  agains: 0,
  ownBack: false,
  relays: [],
  refuseRelay: "",
  there: false,
  stuck: "",
  rings: true,
  taken: [],
  woken: [],
  arrive: (what, bytes) =>
    mock.talk!.store.commit(
      JSON.stringify({
        do: "take",
        id: [...crypto.getRandomValues(new Uint8Array(16))]
          .map((b) => b.toString(16).padStart(2, "0"))
          .join(""),
        kind: 0,
        text: "",
        ...what,
      }),
      undefined,
      bytes && new Uint8Array(bytes),
    ),
  retryAfter: (ms) => limitHomeWait(300, 50, ms),
  lose: (id) => forget(id),
  receive: async (id, name, text) => {
    const sink = await store(id, 0, name);
    await sink.write(new TextEncoder().encode(text));
    await sink.close();
  },
  fill: async (id, file, name, pieces) => {
    try {
      const sink = await store(id, file, name);
      for (const n of pieces) await sink.write(new Uint8Array(n));
      await sink.close();
      return "closed";
    } catch (e) {
      return e instanceof Error ? `${e.name}: ${e.message}` : String(e);
    }
  },
  limit: (bytes) => limitMemory(bytes),
};
(window as unknown as { __mock: Mock }).__mock = mock;
// A dropped relay moves the phone after 300 ms here, not 45 s.
limitHomeWait(300, 50);

const startMock = async (
  tell: (text: string) => boolean | void,
  ownDropped = false,
  again = false,
  talk?: Talk,
) => {
  let kept: unknown = "";
  try {
    kept = JSON.parse(localStorage.getItem(RELAY_KEY) ?? '""');
  } catch {
    kept = "";
  }
  mock.relays.push(typeof kept === "string" ? kept : "");
  // A try at the own relay is counted apart, so `opens` keeps its meaning.
  if (again) mock.agains++;
  else mock.opens.push(ownDropped);
  if ((ownDropped || again) && mock.failOpen) throw new Error("offline");
  mock.push = (change) => tell(JSON.stringify(change));
  mock.talk = talk;
  if (talk)
    talk.mail ??= {
      friends() {},
      forget: (device: string) =>
        talk.store.commit(JSON.stringify({ do: "forget", device })),
    } as unknown as NonNullable<Talk["mail"]>;
  const idOf = (route: string) =>
    JSON.parse(localStorage.getItem("bloop.devices")!).find(
      (d: { route: string }) => d.route === route,
    ).id as string;
  const note = (what: string) => mock.asked.push(what);
  // Fixed when it starts, as a real engine's home is.
  const home = ownDropped
    ? "fallback"
    : again
      ? mock.ownBack
        ? "own"
        : "fallback"
      : mock.home;
  const engine = {
    code: () => `${"5".repeat(64)}@`,
    reach_end: () => {
      mock.reach.ends++;
      mock.reach.drop();
    },
    in_room: async (_route: string, group: string) => mock.call.room === group,
    voice_call: async (
      route: string,
      on: (text: string | null) => void,
      page: (m: Uint8Array) => void,
      group?: string,
    ) => {
      note(group ? `room:${route}:${group}` : `call:${route}`);
      mock.call.hear = (what) => on(what && JSON.stringify(what));
      mock.call.page = (bytes) => page(new Uint8Array(bytes));
      return {
        say: (text: string) => void mock.call.said.push(JSON.parse(text)),
        window: (text: string) => void mock.call.window.push(JSON.parse(text)),
        free: () => void mock.call.freed++,
      };
    },
    glass: async (
      _route: string,
      lease: string,
      window: number,
      page: (m: Uint8Array) => void,
    ) => {
      note(`glass:${lease}:${window}`);
      if (mock.call.refuse) throw new Error(mock.call.refuse);
      mock.call.page = (bytes) => page(new Uint8Array(bytes));
      return {
        say: (text: string) => void mock.call.window.push(JSON.parse(text)),
        free: () => void mock.call.freed++,
      };
    },
    reach_leave: () => leave(),
    reach_ask: async (
      _route: string,
      ask: string,
      on: (text: string) => boolean,
    ) => {
      const asked = JSON.parse(ask);
      mock.reach.asks.push(asked);
      const made = mock.reach.answers[asked.ask];
      const answer = typeof made === "function" ? made(asked) : made;
      if (!answer) return mock.reach.how;
      if (asked.ask !== "follow") {
        if (!on(JSON.stringify(answer))) return "done";
        // As the real engine does: it ends once the page wants no more.
        return new Promise<string>((ok) => {
          hangUp.push(() => ok("away"));
          listening.set(asked.ask, (text) => {
            const more = on(text);
            if (!more) ok("done");
            return more;
          });
        });
      }
      // As the real engine does: a new one takes the place of the last.
      leave();
      mock.reach.most = Math.max(mock.reach.most, ++mock.reach.follows);
      const how = await new Promise<string>((ok) => {
        leave = () => ok("done");
        hangUp.push(() => ok("away"));
        const hear = (text: string) => {
          const more = on(text);
          if (!more) ok("done");
          return more;
        };
        listening.set("follow", hear);
        hear(JSON.stringify(answer));
      });
      mock.reach.follows--;
      return how;
    },
    home: () => (ownDropped || again ? home : mock.home),
    connected: () => (ownDropped || again ? true : mock.connected),
    close: async () => void mock.closed++,
    saved: () => {},
    // No relay: the channel code treats a refusal as the computer being away.
    details: () => Promise.reject(new Error("offline")),
    reach: () =>
      mock.there
        ? Promise.resolve("Relay")
        : Promise.reject(new Error("offline")),
    // What the real engine does with the page's store, without sealing.
    hand_over: async (route: string) => {
      if (!mock.there) return "away";
      const device = idOf(route);
      const tell = (what: object) =>
        talk!.store.commit(JSON.stringify({ device, ...what }));
      if (mock.stuck) {
        await tell({ do: "hold", why: mock.stuck });
        return mock.stuck;
      }
      for (;;) {
        const next = await talk!.store.next(device, 0, true);
        if (!next) return "done";
        const item = JSON.parse(next.item);
        mock.taken.push({ item, bytes: next.bytes?.length ?? 0 });
        await tell({
          do: "mark",
          id: item.id,
          state: "delivered",
          why: "away",
        });
      }
    },
    wake_me: async (
      route: string,
      endpoint: string,
      open: Uint8Array,
      secret: Uint8Array,
    ) => {
      if (!mock.there) throw new Error("offline");
      mock.woken.push({ route, endpoint, sizes: [open.length, secret.length] });
      return mock.rings;
    },
    channel: () => ({ received() {}, free() {} }),
    // What the real engine receives: an absent list, or a Uint32Array.
    accept: (id: string, only?: Uint32Array) =>
      note(
        `accept:${id}:${
          only ? `${only.constructor.name}[${[...only].join(",")}]` : "all"
        }`,
      ),
    decline: (id: string) => note(`decline:${id}`),
    cancel: (id: string) => note(`cancel:${id}`),
    send: (id: string, route: string, files: File[], message: string) => {
      note("send");
      mock.sent.push(id);
      mock.sends.push({ route, names: files.map((f) => f.name), message });
    },
    reply: async (route: string, re: string, text: string) => {
      if (mock.refuse) throw new Error(mock.refuse);
      mock.replies.push({ route, re, text });
    },
    note: async (route: string, text: string) => {
      if (mock.refuse) throw new Error(mock.refuse);
      mock.notes.push({ route, text });
    },
    show: async (name: string) => {
      mock.shows.push(name);
      if (mock.refuse) throw new Error(mock.refuse);
      const wait = new Promise<string>((ok, no) => {
        mock.joined = (who) =>
          typeof who === "string"
            ? no(new Error(who))
            : ok(JSON.stringify(who));
      });
      wait.catch(() => {});
      return {
        code: () => "4821 violet lantern moss",
        wait: () => wait,
        free: () => void mock.hidden++,
      };
    },
    joins: () => {},
    // Stays pending until a check answers it, so the "Connecting…" state can
    // be seen. The answer is the computer's JSON, or an error message.
    pair: (code: string, name: string) =>
      new Promise<string>((resolve, reject) => {
        mock.pairs.push({ code, name });
        mock.answer = (reply) =>
          typeof reply === "string"
            ? reject(new Error(reply))
            : resolve(JSON.stringify(reply));
      }),
  };
  return engine as unknown as Awaited<ReturnType<Opener>>;
};
const open: Opener = Object.assign(startMock, {
  checkRelay: () => mock.refuseRelay,
});

createRoot(document.getElementById("root")!).render(<Shell open={open} />);
