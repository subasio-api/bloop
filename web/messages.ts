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
import {
  gathered,
  type Change,
  type Delivery,
  type GroupView,
  type Reaction,
} from "../ui/message-rules";
import { MESSAGES_DB } from "./keys";

/** How long a message waits for a computer before it is given up, visibly. */
export const EXPIRY = 30 * 24 * 60 * 60 * 1000;
/** The most messages waiting for one computer. */
export const WAITING = 500;
/** The most different signs one side puts on one message, as on a computer. */
const SIGNS = 12;
/** The most bytes of one piece of a voice note, as the engine allows. */
export const PIECE = 40 * 1024;
export const [TEXT, FILES, VOICE, CHANGE, LEFT] = [0, 1, 2, 3, 4];
/** A line of this phone's own about a group. It never travels. */
const NEWS = 254;
/** The key of a group stands where otherwise a device's id does. */
export const isGroup = (id: string) => id.startsWith("g:");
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
  /** What is done to the message `re`. It is no message itself. */
  change?: Change;
  edited?: boolean;
  gone?: boolean;
  /** Who put which sign on it: me, or them, by the device. Oldest first. */
  signs?: { by: string; emoji: string }[];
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
  /** For one of theirs in a group: whose device it came from. */
  author?: string;
  /** One of mine in a group goes to each device by itself. This is how it
   *  stands with `device`, and the message itself is the item `of`. */
  of?: number;
  /** For one that says somebody left: the turn of the list they had. */
  left?: number;
};
type Person = { name: string; since: number; devices: string[] };
/** A group as its maker's list says it, and what was heard since. */
type Group = {
  key: string;
  /** This phone's own id. */
  me: string;
  name: string;
  people: Person[];
  /** The list as its maker signed it, for the engine. */
  kept: { turn: number; list: string; signature: string };
  /** This person is in it. */
  here: boolean;
  /** Deleted here. It comes back when this person is added again. */
  hidden: boolean;
  /** The turn of the list each device is known to have. */
  told: Record<string, number>;
  /** Who left, by the device, and at which turn. */
  away: Record<string, number>;
};
/** The most groups others can put this phone in, as on a computer. */
const GROUPS = 100;
const sentence = (names: string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
/** A message as the screen shows it. */
export type Shown = {
  seq: number;
  id: string;
  mine: boolean;
  /** In a group: the device it came from. */
  author: string;
  /** Something that happened in a group. */
  news: boolean;
  /** Whether this version can show it. */
  known: boolean;
  text: string;
  at: number;
  quote?: { mine: boolean; text: string; author: string };
  files?: MessageFiles;
  /** Its preview can be asked for with `preview`. */
  picture: boolean;
  voice?: { ms: number; parts: number; whole: boolean };
  to: Delivery[];
  edited: boolean;
  gone: boolean;
  reactions: Reaction[];
  /** For one of mine that was edited or deleted: how that stands. */
  follows: Delivery[];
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
const words = (s: string) =>
  plain(s)
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);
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
  private all: Group[] = [];
  /** Whether what is for one device alone may go to it. */
  personal: (device: string) => boolean = () => true;
  private last = 0;
  private turnEnd: Promise<unknown> = Promise.resolve();
  private watchers = new Set<() => void>();
  /** When each device last said that somebody is writing there, by the talk. */
  private typing = new Map<string, Map<string, number>>();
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
    this.all = (await this.own<Group[]>("groups")) ?? [];
    const changed: Item[] = [];
    for (const i of this.items)
      // Bloop was closed while it handed over a note: nobody knows.
      if (i.mine && i.state === "noting")
        changed.push({ ...i, state: "unsure" });
    // It was closed while a voice note was spoken. What there is, is the note.
    for (const first of this.items) {
      if (!first.mine || first.voice?.part !== 0) continue;
      const end = this.pieces(first).at(-1)!;
      if (!end.voice!.last)
        changed.push(
          ...this.send(first.device, now, {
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
      Kept | undefined;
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
      [...items.map((i): Put => ["items", i.seq, JSON.stringify(i)]), ...puts],
      dels,
    );
    const by = new Map(this.items.map((i) => [i.seq, i]));
    for (const i of items) by.set(i.seq, i);
    this.items = [...by.values()].sort((a, b) => a.seq - b.seq);
    if (items.length) this.change();
  }
  private at = (seq: number) => this.items.find((i) => i.seq === seq);
  /** What was worked out from the items as they are. Each change makes a new
      list of them, and typing one letter must not go through all of it. */
  private made?: {
    from: Item[];
    lists: Map<string, Shown[]>;
    legs: Map<number, Item[]>;
    ids: Map<string, Item>;
  };
  private known() {
    if (this.made?.from === this.items) return this.made;
    const legs = new Map<number, Item[]>();
    const ids = new Map<string, Item>();
    for (const i of this.items)
      if (i.of !== undefined) {
        const all = legs.get(i.of);
        if (all) all.push(i);
        else legs.set(i.of, [i]);
      } else if (!i.change && !ids.has(`${i.device} ${i.id}`))
        ids.set(`${i.device} ${i.id}`, i);
    return (this.made = { from: this.items, lists: new Map(), legs, ids });
  }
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
  /** The same, with what goes to each device of a group. */
  private send(device: string, now: number, more: Partial<Item>): Item[] {
    if (!isGroup(device)) return [this.item(device, now, more)];
    const g = this.all.find((g) => g.key === device);
    const it = this.item(device, now, { ...more, state: "delivered" });
    return [it, ...this.copies(it, g ? this.fellows(g) : [], now)];
  }
  private copies = (it: Item, to: string[], now: number) =>
    to.map((d) => this.item(d, now, { id: it.id, kind: it.kind, of: it.seq }));
  /** How one of mine stands, for each device it is for. */
  private legs = (i: Item) =>
    isGroup(i.device) ? (this.known().legs.get(i.seq) ?? []) : [i];
  private inGroup = (key: string) => {
    const g = this.all.find((g) => g.key === key);
    if (!g?.here) throw new Error("You are no longer in this group.");
    return g;
  };
  /** Who of a list left and was not added again since. */
  private gone = (g: Group, p: Person) =>
    p.devices.some((d) => (g.away[d] ?? -1) >= p.since);
  /** The devices a message in it goes to: everybody's others and my own. */
  private fellows(g: Group) {
    const mine = (p: Person) => p.devices.includes(g.me);
    // Whoever was taken out has nobody there. Whoever left still says so.
    if (!g.people.some(mine)) return [];
    return g.people
      .filter((p) => mine(p) || !this.gone(g, p))
      .flatMap((p) => p.devices)
      .filter((d) => d !== g.me);
  }
  /** A group after its list or who left changed, with what no longer goes. */
  private settle(g: Group): [Group, Item[]] {
    const me = g.people.find((p) => p.devices.includes(g.me));
    const here = !!me && !this.gone(g, me);
    const next = { ...g, here, hidden: g.hidden && !here };
    const to = this.fellows(next);
    const out = this.items
      .filter(
        (i) =>
          i.of !== undefined &&
          i.state === "waiting" &&
          !to.includes(i.device) &&
          this.at(i.of)?.device === g.key,
      )
      .map((i): Item => ({ ...i, state: "out", line: undefined }));
    return [next, out];
  }
  private async keepGroup(g: Group, items: Item[], puts: Put[] = []) {
    const all = [...this.all.filter((x) => x.key !== g.key), g];
    await this.keep(items, [...puts, ["own", "groups", JSON.stringify(all)]]);
    this.all = all;
    this.change();
  }
  private news = (g: Group, by: string, text: string, seen = true) =>
    this.item(g.key, Date.now(), {
      mine: false,
      author: by,
      kind: NEWS,
      text,
      seen,
    });
  /** What the maker did, in words that follow their name. */
  private told(old: Group | undefined, g: Group) {
    if (!old) return ["added you to this group"];
    const names = (all: Person[]) =>
      sentence(all.map((p) => (p.devices.includes(g.me) ? "you" : p.name)));
    const missing = old.people.filter(
      (p) =>
        !g.people.some((n) => n.devices.some((d) => p.devices.includes(d))),
    );
    const came = g.people.filter((p) => p.since > old.kept.turn);
    return [
      old.name !== g.name && `named the group ${g.name}`,
      missing.length > 0 && `removed ${names(missing)}`,
      came.length > 0 && `added ${names(came)}`,
    ].filter((x) => x !== false);
  }
  /** What a change makes of the items of its message, as they are now. */
  private changed(of: Item, change: Change, by: string): Item | undefined {
    if (of.gone) return;
    if (change.do === "react") {
      const rest = (of.signs ?? []).filter(
        (s) => s.by !== by || s.emoji !== change.emoji,
      );
      if (!change.on) return { ...of, signs: rest };
      if (rest.filter((s) => s.by === by).length >= SIGNS) return;
      if (rest.length < (of.signs?.length ?? 0)) return;
      return { ...of, signs: [...rest, { by, emoji: change.emoji }] };
    }
    if (change.do === "edit")
      return of.voice ? undefined : { ...of, text: change.text, edited: true };
    return {
      ...of,
      gone: true,
      text: "",
      files: undefined,
      re: undefined,
      signs: undefined,
      bytes: false,
      seen: of.mine ? undefined : true,
    };
  }
  private pieces = (of: Item) =>
    this.items
      .filter(
        (i) =>
          i.voice?.note === (of.voice?.note ?? of.id) &&
          i.device === of.device &&
          i.mine === of.mine &&
          i.author === of.author,
      )
      .sort((a, b) => a.voice!.part - b.voice!.part);
  private waits = (device: string) =>
    this.items.filter(
      (i) => i.mine && i.device === device && i.state === "waiting",
    );
  private room(device: string) {
    const to = isGroup(device) ? this.fellows(this.inGroup(device)) : [device];
    // With one that never comes, the others still talk.
    if (to.length && to.every((d) => this.waits(d).length >= WAITING))
      throw new Error("Too many messages are already waiting to be delivered.");
  }

  // ── What the screen asks ─────────────────────────────────────────────────

  /** React to a message, or edit or delete one of mine. */
  alter(device: string, seq: number, change: Change, now = Date.now()) {
    return this.turn(async () => {
      const it = this.at(seq);
      if (!it || it.device !== device || it.gone)
        throw new Error("That message is gone.");
      const react = change.do === "react";
      if (!react && !it.mine) throw new Error("Only its author can do that.");
      const all = it.voice ? this.pieces(it) : [it];
      const next = (react ? all.slice(0, 1) : all).flatMap(
        (i) => this.changed(i, change, "") ?? [],
      );
      if (!next.length) return;
      if (isGroup(device)) return this.alterGroup(it, all, next, change, now);
      const arrived = all.some((i) => ["delivered", "read"].includes(i.state));
      const waits = all.some((i) => i.state === "waiting");
      // What did not go out yet goes as it is now, or not at all.
      const tell =
        !it.mine ||
        arrived ||
        all.some((i) => i.state === "waiting" && i.line) ||
        (react && waits);
      if (change.do === "delete")
        for (const i of next)
          if (i.state === "waiting" && !i.line) i.state = "expired";
      const items = [...next];
      if (tell) {
        this.room(device);
        items.push(
          this.item(device, now, {
            kind: CHANGE,
            re: it.voice?.note ?? it.id,
            change,
          }),
        );
      }
      await this.keep(
        items,
        [],
        change.do === "delete" ? all.map((i): Del => ["bytes", i.seq]) : [],
      );
      return tell;
    });
  }
  /** The same in a group, where everybody has it or not. */
  private async alterGroup(
    it: Item,
    all: Item[],
    next: Item[],
    change: Change,
    now: number,
  ) {
    const g = this.inGroup(it.device);
    const drop = change.do === "delete";
    const legs = it.mine ? all.flatMap(this.legs) : [];
    // Nobody has to undo what they never got, and it goes as it is now.
    const never = (d: string) =>
      it.mine &&
      legs
        .filter((l) => l.device === d)
        .every((l) =>
          drop || change.do === "edit"
            ? l.state === "waiting" && !l.line
            : false,
        );
    const items = [...next];
    if (drop)
      for (const l of legs)
        if (l.state === "waiting" && !l.line)
          items.push({ ...l, state: "expired" });
    const to = this.fellows(g).filter((d) => !never(d));
    if (to.length) {
      this.room(it.device);
      const m = this.item(it.device, now, {
        kind: CHANGE,
        re: it.voice?.note ?? it.id,
        change,
        state: "delivered",
      });
      items.push(m, ...this.copies(m, to, now));
    }
    await this.keep(
      items,
      [],
      drop ? all.map((i): Del => ["bytes", i.seq]) : [],
    );
    return to.length > 0;
  }
  write(device: string, w: Writing, now = Date.now()): Promise<string> {
    return this.turn(async () => {
      this.room(device);
      const all = this.send(device, now, { text: w.text?.trim(), re: w.re });
      await this.keep(all);
      return all[0].id;
    });
  }
  /** Leave a group and tell the others. */
  leave(key: string, now = Date.now()) {
    return this.turn(async () => {
      const g = this.inGroup(key);
      const items = this.send(key, now, { kind: LEFT, left: g.kept.turn });
      const mine = g.people.find((p) => p.devices.includes(g.me))!;
      const away = { ...g.away };
      for (const d of mine.devices) away[d] = g.kept.turn;
      const [next] = this.settle({ ...g, away });
      await this.keepGroup(next, items);
    });
  }
  /** Delete what was said in a group that is over for this person. */
  drop(key: string) {
    return this.turn(async () => {
      const g = this.all.find((g) => g.key === key);
      if (!g || g.here) throw new Error("Leave the group first.");
      const of = this.items.filter((i) => i.device === key);
      // That one left still has to get there.
      const stay = of.filter((i) => i.kind === LEFT && i.mine);
      const seqs = new Set(
        of.filter((i) => !stay.includes(i)).map((i) => i.seq),
      );
      const all = this.items.filter(
        (i) => seqs.has(i.seq) || (i.of !== undefined && seqs.has(i.of)),
      );
      await this.remove(all);
      await this.keepGroup({ ...g, hidden: true }, []);
    });
  }
  private async remove(all: Item[], puts: Put[] = []) {
    await this.save(
      puts,
      all.flatMap(({ seq }): Del[] => [
        ["items", seq],
        ["bytes", seq],
        ["sealed", seq],
      ]),
    );
    const gone = new Set(all.map((i) => i.seq));
    this.items = this.items.filter((i) => !gone.has(i.seq));
    this.change();
  }
  /** The groups to show, as a computer tells of its own. */
  groups = (): GroupView[] =>
    this.all
      .filter((g) => !g.hidden)
      .map((g) => ({
        key: g.key,
        name: g.name,
        turn: g.kept.turn,
        mine: false,
        here: g.here,
        muted: false,
        unread: this.unread(g.key),
        people: g.people.map((p, i) => ({
          name: p.name,
          devices: p.devices,
          me: p.devices.includes(g.me),
          maker: i === 0,
          left: this.gone(g, p),
        })),
        typing: this.writers(g.key),
        there: [],
      }));
  /** The devices something of a group waits for. */
  waitingFor = (key: string) => [
    ...new Set(
      this.items
        .filter(
          (i) =>
            i.of !== undefined &&
            i.state === "waiting" &&
            this.at(i.of)?.device === key,
        )
        .map((i) => i.device),
    ),
  ];
  /** A message about files that were just offered to the computer. */
  attach(
    device: string,
    files: Omit<MessageFiles, "to" | "here">,
    w: Writing,
    preview?: Uint8Array,
    now = Date.now(),
  ) {
    return this.turn(async () => {
      const [i] = this.send(device, now, {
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
    // In a group it goes once it is whole.
    live &&= !isGroup(device);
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
          const sent = this.send(device, now, {
            kind: VOICE,
            re: part ? undefined : re,
            voice: { note, part, last: last && at + PIECE >= all.length, ms },
            bytes: bytes.length > 0,
          });
          if (!part) for (const i of sent) i.id = note;
          part++;
          items.push(...sent);
          if (bytes.length) puts.push(["bytes", sent[0].seq, bytes]);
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
    const quoted = i.re && this.known().ids.get(`${i.device} ${i.re}`);
    const to = (x: Item): Delivery => ({
      device: x.device,
      state: x.state,
      why: x.why,
      expires: x.expires,
    });
    const news = i.kind === NEWS || i.kind === LEFT;
    const out: Shown = {
      seq: i.seq,
      id: i.voice?.note ?? i.id,
      mine: i.mine,
      author: i.mine ? "" : (i.author ?? i.device),
      news,
      known: news || i.kind === TEXT || !!i.files || !!i.voice || !!i.gone,
      text: i.kind === LEFT ? "left" : i.text,
      at: i.at,
      quote: quoted
        ? {
            mine: quoted.mine,
            author: quoted.mine ? "" : (quoted.author ?? quoted.device),
            text:
              (quoted.gone && "Deleted message") ||
              quoted.text ||
              quoted.files?.name ||
              (quoted.voice ? "Voice note" : ""),
          }
        : undefined,
      files: i.files,
      picture: !!i.files && !!i.bytes,
      to: i.mine ? this.legs(i).map(to) : [],
      edited: !!i.edited && !i.gone,
      gone: !!i.gone,
      reactions: gathered(i.signs ?? []),
      follows: [],
    };
    if (i.mine && (i.edited || i.gone)) {
      const last = this.items.findLast(
        (x) =>
          x.mine &&
          x.device === i.device &&
          x.re === out.id &&
          x.change &&
          x.change.do !== "react",
      );
      if (last) out.follows = this.legs(last).map(to);
    }
    if (i.voice && !i.gone) {
      const all = this.pieces(i);
      const gap = all.findIndex((p, n) => p.voice!.part !== n);
      const here = gap < 0 ? all : all.slice(0, gap);
      const end = here.at(-1)?.voice;
      out.voice = {
        ms: end?.ms ?? 0,
        parts: here.length,
        whole: !!end?.last,
      };
      // It arrived when every piece did.
      if (i.mine) {
        const legs = all.flatMap(this.legs);
        const got = (p: Item) => ["delivered", "read"].includes(p.state);
        out.to = [...new Set(legs.map((l) => l.device))].map((d) => {
          const its = legs.filter((l) => l.device === d);
          return to(its.find((p) => !got(p)) ?? its[0]);
        });
      }
    }
    return out;
  }
  /** Every device something was said with alone. */
  devices = () =>
    new Set(
      this.items
        .filter((i) => i.of === undefined && !isGroup(i.device))
        .map((i) => i.device),
    );
  /** Everything said with a computer, oldest first. */
  list(device: string): Shown[] {
    const { lists } = this.known();
    const kept = lists.get(device);
    if (kept) return kept;
    const notes = new Set<string>();
    const all = this.items
      .filter((i) => {
        if (i.device !== device || i.change || i.of !== undefined) return false;
        if (!i.voice) return true;
        const name = `${i.mine}${i.author}${i.voice.note}`;
        return !notes.has(name) && notes.add(name);
      })
      .map((i) => this.shown(i));
    lists.set(device, all);
    return all;
  }
  /** The messages with every word typed in them, newest first. */
  search = (device: string, typed: string): Shown[] =>
    this.list(device)
      .filter(
        (m) => !m.news && matches(`${m.text} ${m.files?.name ?? ""}`, typed),
      )
      .reverse();
  /** The small picture of the files of a message. */
  preview = (seq: number) => this.load("bytes", seq);
  /** The sound of a voice note, as far as it is here without a gap. */
  async sound(device: string, mine: boolean, note: string, author?: string) {
    const out: Uint8Array<ArrayBuffer>[] = [];
    const any = this.items.find(
      (i) =>
        i.voice?.note === note &&
        i.device === device &&
        i.mine === mine &&
        (!author || (i.author ?? i.device) === author),
    );
    for (const [n, p] of (any ? this.pieces(any) : []).entries()) {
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
        !i.mine &&
        !i.seen &&
        !i.change &&
        i.device === device &&
        !(i.voice?.part ?? 0),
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
  /** The devices somebody is writing at, to this phone or in this group. */
  writers = (talk: string, now = Date.now()) =>
    [...(this.typing.get(talk) ?? [])]
      .filter(([, at]) => now - at < 6000)
      .map(([device]) => device);
  isTyping = (device: string) => this.writers(device).length > 0;
  /** What is waiting for a device and may go there. */
  private mayGo = (device: string) => {
    const all = this.waits(device);
    return this.personal(device) ? all : all.filter((i) => i.of !== undefined);
  };
  /** Whether something waits for this computer that could go. */
  waiting = (device: string) =>
    this.mayGo(device).length > 0 ||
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
    this.items.some(
      (i) => !i.mine && (i.author ?? i.device) === device && i.id === id,
    );
  /** The list of a group. */
  group = (key: string) => {
    const g = this.all.find((g) => g.key === key);
    return g && JSON.stringify(g.kept);
  };
  /** Whether both devices are in one group with this phone. */
  together = (a: string, b: string) =>
    this.all.some(
      (g) =>
        g.here && this.fellows(g).includes(a) && this.fellows(g).includes(b),
    );
  /** Whether what a device writes in this group belongs there. */
  writes = (key: string, device: string) =>
    this.all.some(
      (g) => g.key === key && g.here && this.fellows(g).includes(device),
    );
  /** What waits for a computer after the one at `after`. With `wait`, a voice
      note being spoken to it is waited for. */
  async next(device: string, after: number, wait: boolean) {
    await this.expire();
    for (;;) {
      const i = this.mayGo(device).find((i) => i.seq > after);
      if (i) {
        // In a group, what it says is in the message itself.
        const of = i.of === undefined ? i : this.at(i.of)!;
        const [bytes, sealed] = await Promise.all([
          of.bytes ? this.load("bytes", of.seq) : undefined,
          i.line ? this.load("sealed", i.seq) : undefined,
        ]);
        const g = this.all.find((g) => g.key === of.device);
        const list =
          g && (g.told[device] ?? 0) < g.kept.turn ? g.kept : undefined;
        const item = { ...of, seq: i.seq, group: g?.key, list };
        return { item: JSON.stringify(item), bytes, sealed };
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
      const who: string = c.who ?? c.device;
      if (c.who && !this.writes(c.device, who)) return Promise.resolve();
      const all = this.typing.get(c.device) ?? new Map<string, number>();
      this.typing.set(c.device, all.set(who, Date.now()));
      this.change();
      setTimeout(() => this.change(), 6100);
      return Promise.resolve();
    }
    return this.turn(async () => {
      const puts: Put[] = lines ? [["own", "lines", lines]] : [];
      const mine = this.items.filter((i) => i.mine && i.device === c.device);
      const one = mine.find((i) => i.id === c.id);
      switch (c.do) {
        case "join": {
          const old = this.all.find((g) => g.key === c.group);
          if (old && old.kept.turn >= c.kept.turn) return;
          if (!old && this.all.filter((g) => !g.hidden).length >= GROUPS)
            throw new Error("Too many groups");
          const [g, out] = this.settle({
            told: {},
            away: {},
            hidden: false,
            ...old,
            here: old?.here ?? false,
            key: c.group,
            me: c.me,
            name: c.name,
            people: c.people,
            kept: c.kept,
          });
          const maker = g.people[0].devices[0];
          // Being added is something to look at, once.
          const added = g.here && !old?.here;
          const lines = this.told(old, g);
          return this.keepGroup(g, [
            ...out,
            ...lines.map((text, n) =>
              this.news(g, maker, text, !added || n < lines.length - 1),
            ),
          ]);
        }
        case "told":
        case "shut": {
          const g = this.all.find((g) => g.key === c.group);
          if (!g) return;
          const turn = Math.max(g.told[c.device] ?? 0, c.turn ?? g.kept.turn);
          const out =
            c.do === "told"
              ? []
              : mine
                  .filter(
                    (i) =>
                      i.state === "waiting" &&
                      i.of !== undefined &&
                      this.at(i.of)?.device === g.key,
                  )
                  .map((i): Item => ({ ...i, state: "out", line: undefined }));
          return this.keepGroup(
            { ...g, told: { ...g.told, [c.device]: turn } },
            out,
          );
        }
        case "take": {
          this.typing.get(c.group ?? c.device)?.delete(c.device);
          const i = this.item(c.group ?? c.device, Date.now(), {
            id: c.id,
            author: c.group ? c.device : undefined,
            left: c.left ?? undefined,
            mine: false,
            kind: c.kind,
            text: c.text,
            re: c.re ?? undefined,
            files: c.files ?? undefined,
            voice: c.voice ?? undefined,
            change: c.change ?? undefined,
            bytes: !!bytes,
          });
          const g = this.all.find((g) => g.key === c.group);
          if (g && c.left != null) {
            i.seen = true;
            const who = g.people.find((p) => p.devices.includes(c.device));
            const away = { ...g.away };
            // Nobody leaves a list that is still to be made.
            for (const d of who?.devices ?? [c.device])
              away[d] = Math.max(away[d] ?? 0, Math.min(c.left, g.kept.turn));
            const [next, out] = this.settle({ ...g, away });
            return this.keepGroup(next, [i, ...out], puts);
          }
          if (!i.change) {
            // It may have been changed before it came.
            const about = i.voice?.note ?? i.id;
            let now = i;
            for (const x of this.items)
              if (
                x.device === i.device &&
                x.author === i.author &&
                !x.mine &&
                x.re === about &&
                x.change &&
                x.change.do !== "react"
              )
                now = this.changed(now, x.change, c.device) ?? now;
            if (bytes && !now.gone) puts.push(["bytes", i.seq, bytes]);
            return this.keep([now], puts);
          }
          const change: Change = i.change;
          const about = (mine: boolean) =>
            this.items.filter(
              (x) =>
                x.device === i.device &&
                x.mine === mine &&
                // In a group a sign can be on anybody's.
                (mine || change.do === "react" || x.author === i.author) &&
                !x.change &&
                x.of === undefined &&
                (x.voice?.note ?? x.id) === i.re,
            );
          // A sign may be on one of mine. Only what is theirs can they edit or
          // delete.
          const react = change.do === "react";
          const mine = react ? about(true) : [];
          const all = mine.length ? mine : about(false);
          return this.keep(
            [
              { ...i, seen: true },
              ...(react ? all.slice(0, 1) : all).flatMap(
                (x) => this.changed(x, change, c.device) ?? [],
              ),
            ],
            puts,
            change.do === "delete" ? all.map((x): Del => ["bytes", x.seq]) : [],
          );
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
            unable: ["waiting"],
            out: ["waiting"],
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
          return this.remove(
            this.items.filter((i) => i.device === c.device),
            puts,
          );
        }
        default:
          return this.save(puts, []);
      }
    });
  }
}
