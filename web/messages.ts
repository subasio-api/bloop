// The messages on this phone: encrypted records in the browser's own database
// (IndexedDB), and everything the engine asks of them. The engine seals and
// opens; this keeps. Each change is one transaction, and whatever it means for
// the lines is in the same one, so a page that is closed at any moment leaves a
// message either not yet sealed or sealed once, and either not yet received or
// received whole. The rules are the computer's
// (crates/transfer-core/src/message/store.rs).
//
// Everything is encrypted with a key this browser made and never gives out,
// not even to this page. That protects a copy of the browser's files. It does
// not protect from code that runs at this very address.
import type { Delivery } from "../ui/message-rules";
import { MESSAGES_DB } from "./keys";

/** How long a message waits for a computer before it is given up, visibly. */
export const EXPIRY = 30 * 24 * 60 * 60 * 1000;
/** The most messages waiting for one computer. */
export const WAITING = 500;
/** The most bytes of one piece of a voice note, as the engine allows. */
export const PIECE = 40 * 1024;
export const [TEXT, FILES, VOICE] = [0, 1, 2];
/** The one line people read about where their messages are. */
export const KEPT_HERE =
  "Messages are kept only on this phone. iOS can clear them if you don’t open Bloop for a while.";

export type MessageFiles = {
  transfer: string;
  to: string;
  here: boolean;
  name: string;
  count: number;
  total: number;
};
/** One message as it travels. A voice note is several, one for each piece. */
type Item = {
  seq: number;
  device: string;
  id: string;
  mine: boolean;
  kind: number;
  text: string;
  at: number;
  re?: string;
  files?: MessageFiles;
  voice?: { note: string; part: number; last: boolean; ms: number };
  /** It has bytes of its own: a preview, or sound. */
  bytes?: boolean;
  /** For one of mine: how it stands. */
  state: Delivery["state"];
  why: Delivery["why"];
  expires: number;
  /** The line it was sealed on, once it was. */
  line?: string;
  /** For one of theirs: somebody looked at it. */
  seen?: boolean;
};
/** A message as the screen shows it. */
export type Shown = {
  seq: number;
  id: string;
  mine: boolean;
  /** Whether this version can show it. */
  known: boolean;
  text: string;
  at: number;
  quote?: { mine: boolean; text: string };
  files?: MessageFiles;
  /** Its preview can be asked for with `preview`. */
  picture: boolean;
  voice?: { ms: number; parts: number; whole: boolean };
  to: Delivery[];
};
export type Writing = { text?: string; re?: string };
/** A voice note while it is being spoken. */
export type Spoken = {
  /** What was recorded since the last call, and how long it is so far. */
  add(bytes: Uint8Array, ms: number): Promise<void>;
  end(ms: number): Promise<void>;
  /** Forget it. Only one that did not start to go out can be. */
  discard(): void;
  live: boolean;
};

const hex = (b: Uint8Array) =>
  [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
const newId = () => hex(crypto.getRandomValues(new Uint8Array(16)));
/** Text as people compare it: no case, no accents. */
const plain = (s: string) =>
  s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const words = (s: string) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
/** Every word typed, or its beginning, is in the text. */
export const matches = (text: string, typed: string) => {
  const has = words(text);
  const wanted = words(typed);
  return (
    wanted.length > 0 && wanted.every((w) => has.some((h) => h.startsWith(w)))
  );
};

type StoreName = "own" | "items" | "bytes" | "sealed";
type Put = [StoreName, IDBValidKey, Uint8Array | string];
type Del = [StoreName, IDBValidKey];
type Kept = { iv: Uint8Array<ArrayBuffer>; data: ArrayBuffer };

const done = <T>(r: IDBRequest<T>) =>
  new Promise<T>((ok, no) => {
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
function connect(): Promise<IDBDatabase> {
  const r = indexedDB.open(MESSAGES_DB, 1);
  r.onupgradeneeded = () => {
    for (const name of ["own", "items", "bytes", "sealed"])
      r.result.createObjectStore(name);
  };
  return done(r);
}
/** What a record is, so that none can stand in for another. */
const place = (store: StoreName, key: IDBValidKey) =>
  new TextEncoder().encode(`${store}:${key}`);

export class Messages {
  private items: Item[] = [];
  private last = 0;
  private turnEnd: Promise<unknown> = Promise.resolve();
  private watchers = new Set<() => void>();
  /** When each computer last said that somebody is writing there. */
  private typing = new Map<string, number>();
  /** The voice notes being spoken now, by their id, and to whom. */
  private speaking = new Map<string, string>();
  /** Counts the changes, for screens. */
  changes = 0;
  private constructor(
    private db: IDBDatabase,
    private key: CryptoKey,
  ) {}

  static async open(now = Date.now()): Promise<Messages> {
    const db = await connect();
    const own = db.transaction("own").objectStore("own");
    let key = (await done(own.get("key"))) as CryptoKey | undefined;
    if (!key) {
      key = await crypto.subtle.generateKey(
        { name: "AES-GCM", length: 256 },
        false,
        ["encrypt", "decrypt"],
      );
      const t = db.transaction("own", "readwrite", { durability: "strict" });
      await done(t.objectStore("own").put(key, "key"));
    }
    const all = new Messages(db, key);
    await all.read(now);
    void navigator.storage?.persist?.().catch(() => {});
    return all;
  }
  private async read(now: number) {
    const store = this.db.transaction("items").objectStore("items");
    const [keys, kept] = await Promise.all([
      done(store.getAllKeys()),
      done(store.getAll()) as Promise<Kept[]>,
    ]);
    this.items = await Promise.all(
      kept.map(async (k, i) =>
        JSON.parse(
          new TextDecoder().decode(await this.reveal("items", keys[i], k)),
        ),
      ),
    );
    this.last = this.items.at(-1)?.seq ?? 0;
    const changed: Item[] = [];
    for (const i of this.items)
      // Bloop was closed while it handed over a note: nobody knows.
      if (i.mine && i.state === "noting")
        changed.push({ ...i, state: "unsure" });
    // It was closed while a voice note was spoken. What there is, is the note.
    for (const first of this.items) {
      if (!first.mine || first.voice?.part !== 0) continue;
      const end = this.pieces(first.device, true, first.id).at(-1)!;
      if (!end.voice!.last)
        changed.push(
          this.item(first.device, now, {
            kind: VOICE,
            voice: { ...end.voice!, part: end.voice!.part + 1, last: true },
          }),
        );
    }
    if (changed.length) await this.turn(() => this.keep(changed));
  }
  /** Lets go of the database. Nothing is deleted. */
  async close() {
    await this.turnEnd.catch(() => {});
    this.db.close();
  }

  // ── Records ──────────────────────────────────────────────────────────────

  /** One change after the other, each from what the last one left. */
  private turn<T>(f: () => Promise<T>): Promise<T> {
    const next = this.turnEnd.then(f, f);
    this.turnEnd = next.catch(() => {});
    return next;
  }
  private async hide(
    store: StoreName,
    key: IDBValidKey,
    data: Uint8Array | string,
  ): Promise<Kept> {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const bytes =
      typeof data === "string" ? new TextEncoder().encode(data) : data;
    return {
      iv,
      data: await crypto.subtle.encrypt(
        { name: "AES-GCM", iv, additionalData: place(store, key) },
        this.key,
        bytes as Uint8Array<ArrayBuffer>,
      ),
    };
  }
  private async reveal(store: StoreName, key: IDBValidKey, k: Kept) {
    const plain = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: k.iv, additionalData: place(store, key) },
      this.key,
      k.data,
    );
    return new Uint8Array(plain);
  }
  /** iOS drops the connection to the database while a page sleeps. */
  private async begin(mode: IDBTransactionMode) {
    const names = ["own", "items", "bytes", "sealed"];
    try {
      return this.db.transaction(names, mode, { durability: "strict" });
    } catch {
      this.db = await connect();
      return this.db.transaction(names, mode, { durability: "strict" });
    }
  }
  private async load(store: StoreName, key: IDBValidKey) {
    const t = await this.begin("readonly");
    const kept = (await done(t.objectStore(store).get(key))) as
      | Kept
      | undefined;
    return kept && this.reveal(store, key, kept);
  }
  /** One transaction: all of it is kept, or none. */
  private async save(puts: Put[], dels: Del[]) {
    const hidden = await Promise.all(
      puts.map(async ([s, k, v]) => [s, k, await this.hide(s, k, v)] as const),
    );
    const t = await this.begin("readwrite");
    await new Promise<void>((ok, no) => {
      t.oncomplete = () => ok();
      t.onabort = t.onerror = () => no(t.error ?? new Error("Not kept"));
      for (const [s, k, v] of hidden) t.objectStore(s).put(v, k);
      for (const [s, k] of dels) t.objectStore(s).delete(k);
    });
  }
  /** Keep these as they are now, with whatever else belongs to the change. */
  private async keep(items: Item[], puts: Put[] = [], dels: Del[] = []) {
    // Only what still waits needs its sealed copy.
    for (const i of items)
      if (i.mine && (i.state !== "waiting" || !i.line))
        if (this.at(i.seq)?.line) dels.push(["sealed", i.seq]);
    await this.save(
      [
        ...items.map((i): Put => ["items", i.seq, JSON.stringify(i)]),
        ...puts,
      ],
      dels,
    );
    const by = new Map(this.items.map((i) => [i.seq, i]));
    for (const i of items) by.set(i.seq, i);
    this.items = [...by.values()].sort((a, b) => a.seq - b.seq);
    if (items.length) this.change();
  }
  private at = (seq: number) => this.items.find((i) => i.seq === seq);
  private change() {
    this.changes++;
    for (const w of [...this.watchers]) w();
  }
  /** Called after each change. Returns how to stop. */
  watch(f: () => void) {
    this.watchers.add(f);
    return () => void this.watchers.delete(f);
  }
  /** A new item of mine. */
  private item(device: string, now: number, more: Partial<Item>): Item {
    return {
      seq: ++this.last,
      device,
      id: newId(),
      mine: true,
      kind: TEXT,
      text: "",
      at: now,
      state: "waiting",
      why: "away",
      expires: now + EXPIRY,
      ...more,
    };
  }
  private pieces = (device: string, mine: boolean, note: string) =>
    this.items
      .filter(
        (i) => i.voice?.note === note && i.device === device && i.mine === mine,
      )
      .sort((a, b) => a.voice!.part - b.voice!.part);
  private waits = (device: string) =>
    this.items.filter(
      (i) => i.mine && i.device === device && i.state === "waiting",
    );
  private room(device: string) {
    if (this.waits(device).length >= WAITING)
      throw new Error(
        "Too many messages are already waiting for this computer.",
      );
  }

  // ── What the screen asks ─────────────────────────────────────────────────

  write(device: string, w: Writing, now = Date.now()): Promise<string> {
    return this.turn(async () => {
      this.room(device);
      const i = this.item(device, now, { text: w.text?.trim(), re: w.re });
      await this.keep([i]);
      return i.id;
    });
  }
  /** A message about files that were just offered to the computer. */
  attach(
    device: string,
    files: Omit<MessageFiles, "to" | "here">,
    w: Writing,
    preview?: Uint8Array,
    now = Date.now(),
  ) {
    return this.turn(async () => {
      const i = this.item(device, now, {
        kind: FILES,
        text: w.text?.trim() ?? "",
        re: w.re,
        files: { ...files, to: device, here: false },
        bytes: !!preview?.length,
      });
      await this.keep([i], preview?.length ? [["bytes", i.seq, preview]] : []);
      return i.id;
    });
  }
  /** Begin a voice note. A `live` one goes out while it is spoken. */
  speak(device: string, live: boolean, re?: string): Spoken {
    this.room(device);
    const note = newId();
    let part = 0;
    let buffer: Uint8Array[] = [];
    if (live) this.speaking.set(note, device);
    const cut = async (ms: number, last: boolean) => {
      const all = new Uint8Array(buffer.reduce((n, b) => n + b.length, 0));
      let at = 0;
      for (const b of buffer) (all.set(b, at), (at += b.length));
      buffer = [];
      // Nothing was heard at all, so there is no note.
      if (!all.length && !(last && part)) return;
      const now = Date.now();
      await this.turn(async () => {
        const items: Item[] = [];
        const puts: Put[] = [];
        for (at = 0; at < all.length || (last && !items.length); at += PIECE) {
          const bytes = all.slice(at, at + PIECE);
          const i = this.item(device, now, {
            kind: VOICE,
            re: part ? undefined : re,
            voice: { note, part, last: last && at + PIECE >= all.length, ms },
            bytes: bytes.length > 0,
          });
          if (!part) i.id = note;
          part++;
          items.push(i);
          if (bytes.length) puts.push(["bytes", i.seq, bytes]);
        }
        await this.keep(items, puts);
      });
    };
    return {
      live,
      add: async (bytes, ms) => {
        if (bytes.length) buffer.push(bytes);
        if (live) await cut(ms, false);
      },
      end: async (ms) => {
        try {
          await cut(ms, true);
        } finally {
          this.speaking.delete(note);
          this.change();
        }
      },
      discard: () => {
        if (!live) buffer = [];
      },
    };
  }
  private shown(i: Item): Shown {
    const quoted =
      i.re && this.items.find((x) => x.device === i.device && x.id === i.re);
    const to = (x: Item): Delivery => ({
      device: x.device,
      state: x.state,
      why: x.why,
      expires: x.expires,
    });
    const out: Shown = {
      seq: i.seq,
      id: i.voice?.note ?? i.id,
      mine: i.mine,
      known: i.kind === TEXT || !!i.files || !!i.voice,
      text: i.text,
      at: i.at,
      quote: quoted
        ? {
            mine: quoted.mine,
            text:
              quoted.text ||
              quoted.files?.name ||
              (quoted.voice ? "Voice note" : ""),
          }
        : undefined,
      files: i.files,
      picture: !!i.files && !!i.bytes,
      to: i.mine ? [to(i)] : [],
    };
    if (i.voice) {
      const all = this.pieces(i.device, i.mine, i.voice.note);
      const gap = all.findIndex((p, n) => p.voice!.part !== n);
      const here = gap < 0 ? all : all.slice(0, gap);
      const end = here.at(-1)?.voice;
      out.voice = {
        ms: end?.ms ?? 0,
        parts: here.length,
        whole: !!end?.last,
      };
      // It arrived when every piece did.
      const late = all.find((p) => !["delivered", "read"].includes(p.state));
      if (i.mine) out.to = [to(late ?? all[0])];
    }
    return out;
  }
  /** Every computer something was said with. */
  devices = () => new Set(this.items.map((i) => i.device));
  /** Everything said with a computer, oldest first. */
  list(device: string): Shown[] {
    const notes = new Set<string>();
    return this.items
      .filter((i) => {
        if (i.device !== device) return false;
        if (!i.voice) return true;
        const name = `${i.mine}${i.voice.note}`;
        return !notes.has(name) && notes.add(name);
      })
      .map((i) => this.shown(i));
  }
  /** The messages with every word typed in them, newest first. */
  search = (device: string, typed: string): Shown[] =>
    this.list(device)
      .filter((m) => matches(`${m.text} ${m.files?.name ?? ""}`, typed))
      .reverse();
  /** The small picture of the files of a message. */
  preview = (seq: number) => this.load("bytes", seq);
  /** The sound of a voice note, as far as it is here without a gap. */
  async sound(device: string, mine: boolean, note: string) {
    const out: Uint8Array<ArrayBuffer>[] = [];
    for (const [n, p] of this.pieces(device, mine, note).entries()) {
      if (p.voice!.part !== n) break;
      const bytes = p.bytes && (await this.load("bytes", p.seq));
      if (bytes) out.push(bytes);
    }
    const [a, b] = out[0] ?? [];
    return new Blob(out, {
      type: a === 0x4f && b === 0x67 ? "audio/ogg" : "audio/webm",
    });
  }
  unread = (device: string) =>
    this.items.filter(
      (i) =>
        !i.mine && !i.seen && i.device === device && !(i.voice?.part ?? 0),
    ).length;
  /** Everything from this computer was looked at. */
  look(device: string) {
    if (!this.items.some((i) => !i.mine && !i.seen && i.device === device))
      return;
    void this.turn(() =>
      this.keep(
        this.items
          .filter((i) => !i.mine && !i.seen && i.device === device)
          .map((i) => ({ ...i, seen: true })),
      ),
    ).catch(() => {});
  }
  isTyping = (device: string, now = Date.now()) =>
    now - (this.typing.get(device) ?? -Infinity) < 6000;
  /** Whether something waits for this computer that could go. */
  waiting = (device: string) =>
    this.waits(device).length > 0 ||
    [...this.speaking.values()].includes(device);
  /** Gives up, visibly, on what waited too long. */
  expire(now = Date.now()) {
    const old = (i: Item) =>
      i.mine && i.state === "waiting" && i.expires <= now;
    if (!this.items.some(old)) return Promise.resolve();
    return this.turn(() =>
      this.keep(
        this.items
          .filter(old)
          .map((i) => ({ ...i, state: "expired" as const, line: undefined })),
      ),
    );
  }
  /** Something small of Bloop's own, kept as the messages are. */
  own = async <T>(name: string): Promise<T | undefined> => {
    const bytes = await this.load("own", name);
    return bytes && JSON.parse(new TextDecoder().decode(bytes));
  };
  setOwn = (name: string, value: unknown) =>
    this.turn(() =>
      value === undefined
        ? this.save([], [["own", name]])
        : this.save([["own", name, JSON.stringify(value)]], []),
    );

  // ── What the engine asks (crates/phone/src/message.rs) ───────────────────

  /** The lines, as the engine last saved them. */
  lines = () => this.load("own", "lines");
  has = (device: string, id: string) =>
    this.items.some((i) => !i.mine && i.device === device && i.id === id);
  /** What waits for a computer after the one at `after`. With `wait`, a voice
      note being spoken to it is waited for. */
  async next(device: string, after: number, wait: boolean) {
    await this.expire();
    for (;;) {
      const i = this.waits(device).find((i) => i.seq > after);
      if (i) {
        const [bytes, sealed] = await Promise.all([
          i.bytes ? this.load("bytes", i.seq) : undefined,
          i.line ? this.load("sealed", i.seq) : undefined,
        ]);
        return { item: JSON.stringify(i), bytes, sealed };
      }
      if (!wait || ![...this.speaking.values()].includes(device)) return;
      await new Promise<void>((ok) => {
        const stop = this.watch(() => (stop(), ok()));
      });
    }
  }
  /** One change the engine made: the lines after it, what it means, and the
      bytes that belong to it. Resolves once the browser has all of it. */
  commit(text: string, lines?: Uint8Array, bytes?: Uint8Array): Promise<void> {
    const c = JSON.parse(text);
    if (c.do === "typing") {
      this.typing.set(c.device, Date.now());
      this.change();
      setTimeout(() => this.change(), 6100);
      return Promise.resolve();
    }
    return this.turn(async () => {
      const puts: Put[] = lines ? [["own", "lines", lines]] : [];
      const mine = this.items.filter((i) => i.mine && i.device === c.device);
      const one = mine.find((i) => i.id === c.id);
      switch (c.do) {
        case "take": {
          this.typing.delete(c.device);
          const i = this.item(c.device, Date.now(), {
            id: c.id,
            mine: false,
            kind: c.kind,
            text: c.text,
            re: c.re ?? undefined,
            files: c.files ?? undefined,
            voice: c.voice ?? undefined,
            bytes: !!bytes,
          });
          if (bytes) puts.push(["bytes", i.seq, bytes]);
          return this.keep([i], puts);
        }
        case "seal":
          if (!one || !bytes) throw new Error("That message is gone");
          puts.push(["sealed", one.seq, bytes]);
          return this.keep([{ ...one, line: c.line }], puts);
        case "unseal":
          return this.keep(
            mine
              .filter((i) => i.state === "waiting" && i.line === c.line)
              .map((i) => ({ ...i, line: undefined })),
            puts,
          );
        case "mark": {
          const from: Record<string, string[]> = {
            waiting: ["waiting", "noting"],
            noting: ["waiting"],
            unsure: ["noting"],
            // One given up on can still turn out to have arrived.
            noted: ["waiting", "noting", "unsure", "expired"],
            delivered: ["waiting", "noting", "expired"],
          };
          if (!one || !from[c.state]?.includes(one.state)) return;
          return this.keep([{ ...one, state: c.state, why: c.why }]);
        }
        case "hold":
          return this.keep(
            mine
              .filter((i) => i.state === "waiting" && i.why !== c.why)
              .map((i) => ({ ...i, why: c.why })),
          );
        case "read":
          return this.keep(
            mine
              .filter(
                (i) =>
                  c.ids.includes(i.id) &&
                  ["waiting", "delivered", "expired"].includes(i.state),
              )
              .map((i) => ({ ...i, state: "read" as const })),
          );
        case "forget": {
          const gone = this.items.filter((i) => i.device === c.device);
          await this.save(
            puts,
            gone.flatMap(({ seq }): Del[] => [
              ["items", seq],
              ["bytes", seq],
              ["sealed", seq],
            ]),
          );
          this.items = this.items.filter((i) => i.device !== c.device);
          return this.change();
        }
        default:
          return this.save(puts, []);
      }
    });
  }
}
