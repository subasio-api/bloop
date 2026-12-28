// One conversation with one computer: what was asked, what ran and what came of
// it. The phone, another computer and the window at the computer itself all use
// this, each with its own way there. The computer decides about everything.

export type Block = {
  id: string;
  order: number;
  kind:
    "asked" | "says" | "run" | "terminal" | "did" | "opened" | "asks" | "note";
  of?: string;
  state: "running" | "ended" | "stopped" | "failed" | "waiting" | "yes" | "no";
  code?: number | null;
  text: string;
  more?: string;
  folder?: string;
  began: number;
  until?: number;
  cut?: boolean;
  undo?: boolean;
  changed?: number;
};
export type ModelFile = { name: string; size: number; license?: string };
export type ModelNow = {
  state: "off" | "missing" | "none" | "getting" | "ready";
  name: string;
  there: ModelFile[];
  offers: ModelFile[];
  got: [number, number];
  free: number;
  trouble: string;
  boxed: boolean;
};
export type Now = {
  folder: string;
  home: string;
  system: string;
  shell: string;
  task?: string | null;
  model: ModelNow;
};
type Event = { seq: number } & (
  | { event: "block"; block: Block }
  | { event: "out"; id: string; at: number; text: string }
);
export type Mode = "plan" | "normal" | "autonomous";
/** Something that is done only after one more yes, and what exactly it is. */
export type Yes = {
  /** `line`: a command. `terminal`: a shell that stays open. */
  kind: "line" | "terminal";
  line: string;
  folder: string;
  why?: string;
  /** What is signed. Nothing at the computer itself. */
  card?: unknown;
  /** The block this answers, if a model asked. */
  block?: string;
  /** When it stops being good, by this device's own clock. */
  ends: number;
};

/** The way to the computer. Rejects with a sentence for the person. */
export type Way = {
  lease: string;
  ask(ask: object): Promise<any>;
  /** Until either side ends it. `on` says whether it wants more. */
  stream(ask: object, on: (answer: any) => boolean): Promise<unknown>;
  /** Says yes to a card as the person. Missing at the computer itself. */
  sign?(card: unknown): Promise<object>;
  /** The reason the computer gave, as a sentence. */
  sentence(why: string): string;
};

/** The newest that one block wrote, and no more than a page can hold. */
const MOST = 400_000;
const HERE_AGAIN = 60_000;

export class Room {
  blocks: Block[] = [];
  now?: Now;
  /** `shut`: it is locked, or the permission is gone. `why` says which. */
  state: "asking" | "open" | "shut" | "away" = "asking";
  why = "";
  /** What waits for a yes from the person. */
  yes?: Yes;
  private outs = new Map<string, { from: number; text: string }>();
  private book = "";
  private after = 0;
  private ended = false;
  private hearing = false;
  private timer = 0;
  private wait = 500;
  private typing = new Map<string, { left: string; busy: boolean }>();
  private touched = 0;
  constructor(
    readonly way: Way,
    private changed: () => void,
    /** What a terminal wrote just now, for a view of its own. */
    public onOut: (id: string) => void = () => {},
  ) {
    void this.hear();
  }
  end() {
    this.ended = true;
    clearTimeout(this.timer);
  }
  /** Goes on where it was: after the page was hidden, or an unlock. */
  async hear() {
    if (this.ended || this.hearing) return;
    clearTimeout(this.timer);
    this.hearing = true;
    let refused = "";
    const ask = { ask: "events", book: this.book, after: this.after };
    await this.way
      .stream(this.with(ask), (a) => {
        if (this.ended) return false;
        if (a.say !== "events") {
          refused = a.why || "broken";
          return false;
        }
        this.wait = 500;
        this.state = "open";
        this.take(a.book, a.events, a.now);
        return true;
      })
      .catch(() => {});
    this.hearing = false;
    if (this.ended) return;
    if (refused) {
      [this.state, this.why, this.yes] = ["shut", refused, undefined];
      return this.changed();
    }
    this.state = "away";
    this.changed();
    this.timer = window.setTimeout(() => void this.hear(), this.wait);
    this.wait = Math.min(this.wait * 2, 15_000);
  }
  private with = (ask: object) => ({ lease: this.way.lease, ...ask });
  /** Exported for the checks. */
  take(book: string, events: Event[], now?: Now) {
    if (book !== this.book) {
      this.book = book;
      this.after = 0;
      this.blocks = [];
      this.outs.clear();
    }
    if (now) this.now = now;
    const wrote = new Set<string>();
    for (const e of events) {
      if (e.seq <= this.after) continue;
      this.after = e.seq;
      if (e.event === "block") {
        const at = this.blocks.findIndex((b) => b.id === e.block.id);
        if (at >= 0) this.blocks[at] = e.block;
        else {
          this.blocks.push(e.block);
          this.blocks.sort((a, b) => a.order - b.order);
        }
      } else if (e.event === "out") {
        const o = this.outs.get(e.id) ?? { from: 0, text: "" };
        o.text += e.text;
        if (o.text.length > MOST) {
          const over = o.text.length - Math.round(MOST * 0.8);
          o.text = o.text.slice(over);
          o.from += over;
        }
        this.outs.set(e.id, o);
        wrote.add(e.id);
      }
    }
    wrote.forEach((id) => this.onOut(id));
    this.changed();
  }
  /** What a block wrote, as far as this device has it. */
  out = (id: string) => this.outs.get(id)?.text ?? "";
  /** From this letter on, counted from the first one that came here. */
  outFrom(id: string, at: number): { text: string; next: number } {
    const o = this.outs.get(id);
    if (!o) return { text: "", next: at };
    return {
      text: o.text.slice(Math.max(0, at - o.from)),
      next: o.from + o.text.length,
    };
  }
  /** One question. A locked computer shows its lock, whatever was asked. */
  private async ask(ask: object): Promise<any> {
    const a = await this.way.ask(this.with(ask));
    if (a.say !== "no") return a;
    if (a.why === "locked") {
      [this.state, this.why, this.yes] = ["shut", "locked", undefined];
      this.changed();
    }
    throw new Error(this.way.sentence(a.why));
  }
  /** Tells the computer that somebody is here, now and then. */
  touch() {
    if (this.state !== "open" || Date.now() - this.touched < HERE_AGAIN) return;
    this.touched = Date.now();
    this.ask({ ask: "here" }).catch(() => {});
  }

  /** A line exactly as it was typed. */
  async command(line: string) {
    const a = await this.ask({ ask: "command", line });
    if (a.say === "asks")
      this.want({ kind: "line", line: a.line, why: a.why, card: a.card });
  }
  /** Shows what is asked. What a card says is what runs, so it must say the same. */
  private want(y: Omit<Yes, "ends" | "folder"> & { folder?: string }) {
    const c = y.card as
      | { made_at?: number; expires_at?: number; args?: string[]; cwd?: string }
      | undefined;
    if (c && y.kind === "line" && c.args?.at(-1) !== y.line)
      throw new Error(this.way.sentence("card-changed"));
    const lasts = Math.min((c?.expires_at ?? 0) - (c?.made_at ?? 0), 300);
    this.yes = {
      folder: this.now?.folder ?? "",
      ...y,
      ...(c?.cwd && { folder: c.cwd }),
      ends: c ? Date.now() + lasts * 1000 : Infinity,
    };
    this.changed();
  }
  /** The person said yes to what is shown, and to nothing else. */
  async agree(rows = 24, columns = 80): Promise<string | undefined> {
    const y = this.yes!;
    const { card } = y;
    const signed =
      card && this.way.sign
        ? { card, approval: await this.way.sign(card) }
        : undefined;
    const ask =
      y.kind === "terminal"
        ? { ask: "terminal", rows, columns, ...signed }
        : y.block
          ? { ask: "agree", block: y.block, ...signed }
          : signed
            ? { ask: "command-signed", ...signed }
            : { ask: "command", line: y.line, sure: true };
    this.yes = undefined;
    this.changed();
    return (await this.ask(ask)).run;
  }
  /** Not that. Its card runs out by itself. */
  drop() {
    this.yes = undefined;
    this.changed();
  }
  /** Opens the person's shell, after a yes of its own where one is needed. */
  async terminal(rows = 24, columns = 80): Promise<string | undefined> {
    if (!this.way.sign)
      return (await this.ask({ ask: "terminal", rows, columns })).run;
    const { card } = await this.ask({ ask: "unlock-card", terminal: true });
    this.want({ kind: "terminal", line: "", card });
  }
  /** What a model asked for: shows the exact line to say yes to. */
  async review(b: Block) {
    const about = { line: b.text, why: b.more, folder: b.folder, block: b.id };
    if (!this.way.sign) return this.want({ kind: "line", ...about });
    const { card } = await this.ask({ ask: "review", block: b.id });
    this.want({ kind: "line", ...about, card });
  }
  refuse = (block: string) => this.ask({ ask: "refuse", block });
  say = (text: string, mode: Mode, net: boolean) =>
    this.ask({ ask: "say", text, mode, net });
  halt = (block: string) => this.ask({ ask: "halt", block });
  undo = (block: string) => this.ask({ ask: "undo", block });
  folder = (path: string) => this.ask({ ask: "folder", path });
  clear = () => this.ask({ ask: "clear" });
  lock = () => this.ask({ ask: "lock" });
  model = (act: string, name = "") => this.ask({ ask: "model", act, name });
  resize = (block: string, rows: number, columns: number) =>
    this.ask({ ask: "resize", block, rows, columns }).catch(() => {});
  /** Keys go one after another, in the order they were pressed. */
  type(block: string, text: string) {
    const t = this.typing.get(block) ?? { left: "", busy: false };
    this.typing.set(block, t);
    t.left += text;
    if (!t.busy) void this.send(block, t);
  }
  private async send(block: string, t: { left: string; busy: boolean }) {
    t.busy = true;
    while (t.left && !this.ended) {
      // At most what the computer takes at once, and never half a letter.
      const now = [...t.left].slice(0, 2000).join("");
      t.left = t.left.slice(now.length);
      try {
        await this.ask({ ask: "type", block, text: now });
      } catch {
        // It ended, or is locked: the rest would go nowhere.
        t.left = "";
      }
    }
    t.busy = false;
  }
}

/** Why a line needs one more yes. */
export const WHY: Record<string, string> = {
  deletes: "This deletes or empties something.",
  admin: "This asks for administrator rights.",
  installs:
    "This installs or removes programs, or runs something from the internet.",
  power: "This turns the computer off, restarts it or logs out.",
  disk: "This works on a whole disk.",
  system: "This changes the system’s own settings.",
  ends: "This ends other programs.",
  unclear: "Bloop can’t tell beforehand what this does.",
};
export const size = (bytes: number) =>
  bytes >= 1e9
    ? `${(bytes / 1e9).toFixed(1)} GB`
    : `${Math.round(bytes / 1e6)} MB`;
/** How long something took, or takes. */
export const lasted = (ms: number) => {
  const s = Math.max(0, ms) / 1000;
  if (s < 10) return `${s.toFixed(1)} s`;
  if (s < 60) return `${Math.round(s)} s`;
  const m = Math.floor(s / 60);
  return m < 60
    ? `${m} min ${Math.round(s % 60)} s`
    : `${Math.floor(m / 60)} h ${m % 60} min`;
};
/** A path as people say it. */
export const tidy = (path: string, home: string) =>
  path === home
    ? "Home folder"
    : home && path.startsWith(home) && /[\\/]/.test(path[home.length])
      ? `~${path.slice(home.length)}`
      : path;
