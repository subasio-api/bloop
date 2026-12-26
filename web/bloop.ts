// The browser half of the phone app: identity, storage and the direct channel.
// Everything that touches files or keys on the wire is in the engine.
import init, { Engine } from "./engine/phone.js";
import { Line, type Device } from "./line";
import { DEVICES_KEY, IDENTITY_KEY } from "./keys";
import type { StoreRequest } from "./store.worker";
import { isHeard, type Heard } from "./reply";
import { blocksPhoneMove, homeCheckEvery, homeOf, HomeMover } from "./home";
import {
  applyPersonalRelay,
  engineRelayProblem,
  RELAY_KEY,
  RELAY_SAVED,
  relayProblem,
  storedRelay,
} from "./relay";

export type { Device } from "./line";
export type Change = {
  id: string;
  state: string;
  error?: string;
  done?: number;
  total?: number;
  direct?: boolean;
  /** True when the relay carrying it is one of the owner's own (fast) relays
      rather than a shared public one. An older engine never says. */
  personal?: boolean;
  from?: string;
  /** `thumb` is a preview the computer made, checked by the engine. It is
      shown on the request only and never written to history. */
  files?: { name: string; size: number; thumb?: { type: string; data: string } }[];
  message?: string;
  /** The transfer's id (64 hex), which a reply about it names. Reported on a
      request and when a send is offered. */
  transfer?: string;
};
const keep = {
  read<T>(key: string, fallback: T): T {
    try {
      return JSON.parse(localStorage.getItem(key) ?? "") as T;
    } catch {
      return fallback;
    }
  },
  /** Storage can be blocked or full (private modes, quota). The app keeps
      working for this visit; it just cannot remember anything. */
  write(key: string, value: unknown): boolean {
    try {
      localStorage.setItem(key, JSON.stringify(value));
      return true;
    } catch {
      return false;
    }
  },
};

/** Received files wait here until the person saves them. */
const received = new Map<string, File[]>();
export const files = (transfer: string) => received.get(transfer) ?? [];

type Sink = {
  write(bytes: Uint8Array<ArrayBuffer>): Promise<void>;
  close(): Promise<void>;
};
let worker: Worker | undefined;
let calls = 0;
const waiting = new Map<number, [(v: unknown) => void, (e: unknown) => void]>();
function disk(request: StoreRequest, move: Transferable[] = []) {
  if (!worker) {
    worker = new Worker(new URL("./store.worker.ts", import.meta.url), {
      type: "module",
    });
    worker.onmessage = ({ data }) => {
      const [done, fail] = waiting.get(data.call) ?? [];
      waiting.delete(data.call);
      if (data.error) fail?.(new Error(data.error));
      else done?.(data.file);
    };
    // A worker that cannot start (blocked, or its file failed to load) never
    // answers. Fail every waiting call so receiving falls back to memory
    // instead of hanging, and let the next call try a fresh worker.
    const dead = worker;
    const broken = () => {
      if (worker === dead) worker = undefined;
      dead.terminate();
      const all = [...waiting.values()];
      waiting.clear();
      for (const [, fail] of all) fail(new Error("Storage is not available"));
    };
    worker.onerror = (e) => {
      e.preventDefault();
      broken();
    };
    worker.onmessageerror = broken;
  }
  const call = ++calls;
  return new Promise((done, fail) => {
    waiting.set(call, [done, fail]);
    worker!.postMessage({ ...request, call }, move);
  });
}
/** Most a receive may keep in memory, across all transfers, when the browser
    has no private file storage for it. Beyond this the receive fails with a
    clear reason instead of filling the phone's memory. */
export const MEMORY_LIMIT = 256 * 1024 * 1024;
let memoryLimit = MEMORY_LIMIT;
/** Only the offline browser checks (mock-app.html) lower it. */
export const limitMemory = (bytes: number) => void (memoryLimit = bytes);
/** Bytes kept in memory, by transfer, until saved or dismissed. */
const inMemory = new Map<string, number>();
const memoryUsed = () => [...inMemory.values()].reduce((a, b) => a + b, 0);
/** The engine shows this error's message as the reason, on both devices. */
export class StoreError extends Error {
  override name = "BloopStore";
}
export const TOO_LARGE =
  "Too large for this browser to keep. Open Bloop from the Home Screen, or send fewer files at once.";

/** Keep a large file out of memory where the browser allows it. */
export async function store(
  id: string,
  file: number,
  path: string,
): Promise<Sink> {
  const name = path.split("/").pop()!;
  const add = (f: File) => void received.set(id, [...files(id), f]);
  const key = `${id}-${file}`;
  try {
    await disk({ do: "open", key });
    return {
      write: async (bytes) => {
        await disk({ do: "write", key, bytes }, [bytes.buffer]);
      },
      close: async () => {
        const saved = (await disk({ do: "close", key })) as File;
        add(new File([saved], name, { type: kind(name) }));
      },
    };
  } catch {
    const parts: Blob[] = [];
    let size = 0;
    return {
      write: async (bytes) => {
        if (memoryUsed() + bytes.length > memoryLimit) {
          // Release this file's share; the receive ends here.
          inMemory.set(id, (inMemory.get(id) ?? 0) - size);
          parts.length = size = 0;
          throw new StoreError(TOO_LARGE);
        }
        parts.push(new Blob([bytes]));
        size += bytes.length;
        inMemory.set(id, (inMemory.get(id) ?? 0) + bytes.length);
      },
      close: async () => add(new File(parts, name, { type: kind(name) })),
    };
  }
}
export function forget(transfer: string) {
  received.delete(transfer);
  inMemory.delete(transfer);
  void disk({ do: "forget", key: transfer }).catch(() => {});
}
/** Phones choose where a shared file may go by its type. */
function kind(name: string) {
  const types: Record<string, string> = {
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    png: "image/png",
    gif: "image/gif",
    webp: "image/webp",
    heic: "image/heic",
    heif: "image/heif",
    mp4: "video/mp4",
    mov: "video/quicktime",
    mp3: "audio/mpeg",
    m4a: "audio/mp4",
    wav: "audio/wav",
    pdf: "application/pdf",
    txt: "text/plain",
    csv: "text/csv",
    zip: "application/zip",
  };
  return (
    types[name.split(".").pop()!.toLowerCase()] ?? "application/octet-stream"
  );
}

/** Starts the engine; `tell` receives each transfer change as JSON text.
    For a reply or quick note a computer sent, `tell` answers whether the page
    kept it, and the engine passes that answer back. */
export type Opener = ((
  tell: (text: string) => boolean | void,
  /** The owner's relay was lost while the page ran: start on the public
      relays straight away (see home.ts). */
  ownDropped?: boolean,
  /** A second engine beside a running one: files the page still holds stay
      put. Set when the phone tries its own relay again, or its relay was
      changed (see home.ts). */
  again?: boolean,
) => Promise<Engine>) & {
  /** The engine's own refusal of a personal relay address, or "" when it
      takes it (see `engineRelayProblem`). Without it only the page checks. */
  checkRelay?(choice: string): string;
};
const startEngine = async (
  tell: (text: string) => boolean | void,
  ownDropped = false,
  again = false,
): Promise<Engine> => {
  await init();
  let identity = keep.read<number[] | null>(IDENTITY_KEY, null);
  if (identity?.length !== 32) {
    identity = [...Engine.identity()];
    keep.write(IDENTITY_KEY, identity);
    void navigator.storage?.persist?.();
  }
  const key = new Uint8Array(identity);
  applyPersonalRelay(Engine, keep.read<unknown>(RELAY_KEY, ""));
  if (ownDropped || again) {
    // Typed here, so the page still builds against an engine built before it.
    const start = (
      Engine as unknown as {
        start_home?(
          identity: Uint8Array,
          tell: unknown,
          store: unknown,
          ownDropped: boolean,
        ): Promise<Engine>;
      }
    ).start_home;
    if (typeof start !== "function") throw new Error("Engine cannot move");
    // A second engine: received files the page still holds stay put.
    return start.call(Engine, key, tell, store, ownDropped);
  }
  void disk({ do: "clear" }).catch(() => {});
  return Engine.start(key, tell, store);
};
const openEngine: Opener = Object.assign(startEngine, {
  // Only asked while an engine runs, so the module is loaded.
  checkRelay: (choice: string) =>
    engineRelayProblem(Engine, choice, keep.read<unknown>(RELAY_KEY, "")),
});

export class Bloop {
  devices = keep.read<Device[]>(DEVICES_KEY, []);
  /** False when the browser refused to save the paired computers. */
  remembered = true;
  private lines = new Map<string, Line>();
  /** The last state the engine reported for each transfer. */
  private states = new Map<string, string>();
  private mover: HomeMover<Engine>;
  private constructor(
    private engine: Engine,
    private changed: () => void,
    tell: (text: string) => boolean | void,
    private open: Opener,
  ) {
    this.mover = new HomeMover<Engine>({
      engine: () => this.engine,
      busy: () => [...this.states.values()].some(blocksPhoneMove),
      open: () => open(tell, true),
      reopen: () => open(tell, false, true),
      swap: (next) => this.swap(next),
    });
    this.sync();
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden) this.wake();
    });
    addEventListener("online", () => this.wake());
    setInterval(() => void this.mover.check(Date.now()), homeCheckEvery());
  }
  /** `open` is only replaced by the offline browser checks (mock-app.html),
      which run the real screens against a stand-in engine. */
  static async start(
    tell: (c: Change) => void,
    changed: () => void,
    open: Opener = openEngine,
    /** Decides whether a reply or quick note from a computer is kept. Never
        given, nothing is kept and the computer is told so. */
    hear: (n: Heard) => boolean = () => false,
  ) {
    let states: Map<string, string> | undefined;
    const told = (text: string) => {
      const c = JSON.parse(text);
      // Notes are not transfers: they never reach the transfer list.
      if (isHeard(c)) return hear(c) === true;
      if (typeof c?.id === "string" && typeof c.state === "string")
        states?.set(c.id, c.state);
      tell(c);
    };
    const bloop = new Bloop(await open(told), changed, told, open);
    states = bloop.states;
    return bloop;
  }
  /** Use a new engine with the same identity. Lines reopen on it; received
      files, saved computers and history are the page's and stay. */
  private swap(next: Engine) {
    for (const line of this.lines.values()) line.end();
    this.lines.clear();
    this.engine = next;
    this.sync();
  }
  private sync() {
    this.remembered = keep.write(DEVICES_KEY, this.devices);
    this.engine.saved(this.devices.map((d) => d.id));
    for (const [id, line] of this.lines)
      if (!this.devices.some((d) => d === line.device)) {
        line.end();
        this.lines.delete(id);
      }
    for (const d of this.devices)
      if (!this.lines.has(d.id))
        this.lines.set(
          d.id,
          new Line(this.engine, d, this.changed, () => this.seen(d.id)),
        );
    this.changed();
  }
  /** Notes that this computer just answered or finished a transfer. Stored
      at most once a minute, so a flapping link does not rewrite storage. */
  seen(id: string, now = Date.now()) {
    const d = this.devices.find((x) => x.id === id);
    if (!d || (d.seen !== undefined && now - d.seen < 60_000 && now >= d.seen))
      return;
    d.seen = now; // same object: the line holds it by reference
    this.remembered = keep.write(DEVICES_KEY, this.devices);
    this.changed();
  }
  state = (id: string) => this.lines.get(id)?.state ?? "Looking";
  /** The relay the running engine waits on ("own", "fallback", "public"), or
      undefined for an engine that cannot say. Read again after a move. */
  home = () => homeOf(this.engine)?.home;
  wake() {
    for (const line of this.lines.values()) line.wake();
  }
  /** The personal relay kept on this phone ("" for none). */
  relay = () => storedRelay(keep.read<unknown>(RELAY_KEY, ""));
  /** Keeps a personal relay address ("" clears it) and starts the engine
      again on it, the desktop's Save relay. Refused, and nothing kept, while
      files are moving or a request waits, for a bad address, or when the
      browser cannot store it. Resolves with what to tell the person; rejects
      with the reason it was refused. Paired computers, history and held files
      are untouched; only the engine is replaced. */
  async setRelay(text: string): Promise<string> {
    const next = text.trim();
    const problem = relayProblem(next) || (next && this.open.checkRelay?.(next));
    if (problem) throw new Error(problem);
    if ([...this.states.values()].some(blocksPhoneMove))
      throw new Error(RELAY_SAVED.busy);
    if (next === this.relay()) return "";
    if (!keep.write(RELAY_KEY, next)) throw new Error(RELAY_SAVED.unsaved);
    const done = await this.mover.restart();
    this.changed();
    if (done !== "restarted") return RELAY_SAVED.later;
    return next ? RELAY_SAVED.set : RELAY_SAVED.cleared;
  }
  /** Drops this device's open direct channel; it reconnects by itself.
      Returns whether a channel was open. */
  cut = (id: string) => this.lines.get(id)?.cut() ?? false;
  /** Redeems the code but saves nothing: the person confirms the safety ID
      first, then calls `add`. */
  async pair(code: string, name: string): Promise<Device> {
    return JSON.parse(await this.engine.pair(code, name));
  }
  add(device: Device) {
    this.devices = [...this.devices.filter((d) => d.id !== device.id), device];
    this.sync();
  }
  /** Changes only the name shown here. The id and route stay, so the pairing
      and its open line are untouched. Returns whether anything changed. */
  rename(id: string, name: string) {
    const d = this.devices.find((x) => x.id === id);
    const next = name.trim().replace(/\s+/g, " ").slice(0, 60);
    if (!d || !next || next === d.name) return false;
    d.name = next; // same object: the line holds it by reference
    this.devices = [...this.devices];
    this.sync();
    return true;
  }
  remove(id: string) {
    this.devices = this.devices.filter((d) => d.id !== id);
    this.sync();
  }
  send(id: string, to: Device, files: File[], message: string) {
    this.engine.send(id, to.route, files, message);
  }
  /** `only`: positions in the request's file list; left out takes them all. */
  accept = (id: string, only?: number[]) =>
    this.engine.accept(id, only ? Uint32Array.from(only) : undefined);
  decline = (id: string) => this.engine.decline(id);
  cancel = (id: string) => this.engine.cancel(id);
  /** Replies to a saved computer about the transfer `re`. Resolves once the
      computer kept it; rejects with a reason to show otherwise. */
  async reply(device: string, re: string, text: string): Promise<void> {
    const to = this.devices.find((d) => d.id === device);
    if (!to) throw new Error("This phone is not connected to that computer");
    // Typed here, so the page still builds against an engine built before
    // replies existed; such an engine says so instead of failing to load.
    const engine = this.engine as unknown as {
      reply?(route: string, re: string, text: string): Promise<void>;
    };
    if (typeof engine.reply !== "function")
      throw new Error("This version of Bloop cannot send replies yet.");
    await engine.reply(to.route, re, text);
  }
  /** Sends a quick note, about no transfer, to a saved computer. */
  async note(device: string, text: string): Promise<void> {
    const to = this.devices.find((d) => d.id === device);
    if (!to) throw new Error("This phone is not connected to that computer");
    const engine = this.engine as unknown as {
      note?(route: string, text: string): Promise<void>;
    };
    if (typeof engine.note !== "function")
      throw new Error("This version of Bloop cannot send notes yet.");
    await engine.note(to.route, text);
  }
}
