// Bloop Reach on the phone: what one computer allows, how it is doing, and what
// runs there. It exists while its page is open and on screen, and asks nothing
// otherwise.
import { approve, makeKey, readCard, type Card, type Key } from "./approve";
import { REACH_KEY } from "./keys";
import type { Device } from "./line";

export type Lease = {
  id: string;
  may: "look" | "run" | "glass";
  until: number;
  folders: string[];
};
export type Run = {
  id: string;
  words: string[];
  folder: string;
  began: number;
  state: "running" | "ended" | "stopped" | "failed";
  code: number | null;
};
export type Notice = {
  at: number;
  what: "line" | "end" | "quiet" | "file";
  run: string | null;
  text: string;
};
export type Allowed = {
  leases: Lease[];
  approves: "yes" | "waiting" | "no";
  runs: Run[];
  notices: Notice[];
};
export type Numbers = {
  at: number;
  cpu: number;
  cores: number;
  memory: [number, number];
  disk: [number, number];
  up: number;
  busy: { name: string; cpu: number; memory: number }[];
  windows: string[] | null;
};
export type Rules = { line?: string; end?: boolean; quiet?: number };

/** A window of the computer that is not private. */
export type Window = { id: number; app: string; title: string };

/** What the phone keeps: whether it is on, and the public half of its key. */
export type ReachChoice = { on: boolean; key?: Key };
export function reachChoice(): ReachChoice {
  try {
    const c = JSON.parse(localStorage.getItem(REACH_KEY) ?? "null");
    const k = c?.key;
    const whole =
      k &&
      ["passkey", "web-crypto"].includes(k.kind) &&
      [k.id, k.point, k.origin].every((x) => typeof x === "string");
    return { on: c?.on === true, ...(whole && { key: k as Key }) };
  } catch {
    return { on: false };
  }
}
export function keepReachChoice(c: ReachChoice): boolean {
  try {
    localStorage.setItem(REACH_KEY, JSON.stringify(c));
    return true;
  } catch {
    return false;
  }
}

/** The part of the engine this needs. */
export type Asker = {
  code(): string;
  reach_ask(
    route: string,
    ask: string,
    on: (text: string) => boolean,
  ): Promise<string>;
  /** Stops the one `follow` there is. */
  reach_leave(): void;
  reach_end(id: string): void;
  /** A window as it is, until freed. Rejects with the reason. */
  glass(
    route: string,
    lease: string,
    window: number,
    page: (m: Uint8Array<ArrayBuffer>) => void,
  ): Promise<{ say(text: string): void; free(): void }>;
};

/** Cut a typed line into a program and its arguments, as a shell would, and
    without one: nothing else in it has a meaning. `undefined` while a quote is
    open. */
export function wordsOf(line: string): string[] | undefined {
  const words: string[] = [];
  let word: string | undefined;
  let quote = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    const next = line[i + 1];
    if (quote) {
      if (c === quote) quote = "";
      else if (c === "\\" && quote === '"' && (next === '"' || next === "\\"))
        word += line[++i];
      else word += c;
    } else if (c === '"' || c === "'") {
      quote = c;
      word ??= "";
    } else if (/\s/.test(c)) {
      if (word !== undefined) words.push(word);
      word = undefined;
      // Any other backslash is one, as in C:\Tools.
    } else if (c === "\\" && next !== undefined && /[\s"'\\]/.test(next))
      word = (word ?? "") + line[++i];
    else word = (word ?? "") + c;
  }
  if (quote) return undefined;
  if (word !== undefined) words.push(word);
  return words;
}
/** Typed for a shell, which there is none of. */
export const looksLikeShell = (words: string[]) =>
  words.some(
    (w) => /^(\||\|\||&&?|;|[012]?>>?|<)/.test(w) || /[;*$`]|^~/.test(w),
  );

const HIDDEN =
  // eslint-disable-next-line no-control-regex
  /[\0-\x08\x0b-\x1f\x7f-\x9f\xad\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/g;
/** What a program wrote, as plain text: without colors, moves of the cursor,
    or anything that hides or reorders what is there. */
export const readable = (raw: string) =>
  raw
    // eslint-disable-next-line no-control-regex
    .replace(
      /\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[[(][0-?]*[ -/]*[@-~]?|\x1b./g,
      "",
    )
    .replace(/\r+\n/g, "\n")
    // A line written over itself, such as progress, shows as it was last.
    .replace(/[^\n]*\r(?=[^\n])/g, "")
    .replace(HIDDEN, "");

const WHY: Record<string, string> = {
  killed: "Reach was stopped on the computer. Allow this phone again there.",
  revoked: "The computer took this back. Allow this phone again there.",
  expired: "The time is over. Allow this phone again on the computer.",
  "no-lease":
    "The computer no longer allows this. Allow this phone again there.",
  "not-yours":
    "The computer doesn’t list this phone as yours. Mark it as your own there.",
  "too-many-requests":
    "That was too much at once. Allow this phone again on the computer.",
  "too-many-cards": "Too many commands wait for an answer. Answer those first.",
  "too-many-running": "Four commands run already. Stop one first.",
  "program-not-found":
    "The computer has no such program in its usual places. Type its full path.",
  "outside-folders":
    "That is not in the folder this phone may use. Choose one inside it.",
  text: "That has characters nobody can see. Type it again by hand.",
  "bad-pattern": "The computer can’t look for those words. Try simpler ones.",
  "program-changed":
    "The program changed since you saw it. Review the command again.",
  "card-expired": "That took more than five minutes. Review the command again.",
  "card-used":
    "That command was answered already. Review it again to run it once more.",
  "card-changed": "The command changed on the way. Review it again.",
  "unknown-card":
    "The computer no longer waits for that. Review the command again.",
  "unknown-key":
    "The computer doesn’t know this phone’s key. Set up approving again.",
  "bad-signature":
    "The computer could not check this approval. Set up approving again.",
  "copied-passkey":
    "This passkey may have been copied. Set up approving again with a new one.",
  "no-screen": "That computer can’t show windows. Update Bloop there.",
  "screen-not-allowed":
    "The computer doesn’t let Bloop see its windows. Allow Bloop there, in its settings under Screen Recording.",
  "could-not-start": "The computer could not start it. Check the command.",
  audit: "The computer can’t keep its record. Open Reach there.",
  busy: "The computer is busy with other requests. Try again in a moment.",
};
export const sentence = (why: string) =>
  WHY[why] ?? "The computer refused this. Open Reach there, then try again.";
export const AWAY =
  "The computer can’t be reached. Open Bloop on it, then try again.";
export const OFF =
  "Reach is off on that computer. Turn it on there, in Settings.";

export type Waiting = {
  card: Card;
  rules: Rules;
  /** When it stops being good, by this phone's own clock. */
  ends: number;
};
/** What one program wrote, as far as this page has it. */
export type Shown = {
  run: Run;
  text: string;
  /** The first byte that is not here yet. */
  from: number;
  /** Something is missing: at the start, or where the text says so. */
  cut?: "start" | "middle";
  /** It is over and all of it is here. */
  whole: boolean;
  /** Why no more comes, as a sentence. */
  over?: string;
  /** The lease under which the computer refused to show more. */
  refused?: string;
};
export class Pulse {
  way: "asking" | "here" | "away" | "off" | "not-yours" = "asking";
  allowed?: Allowed;
  numbers?: Numbers;
  /** The command that waits for the person. */
  waiting?: Waiting;
  /** The program whose output is open, and that output. */
  open?: Shown;
  /** The one output being followed. */
  private following?: Shown;
  private again = 0;
  private ended = false;
  private looking = "";
  private timer = 0;
  private wait = 1000;
  constructor(
    private engine: () => Asker,
    readonly device: Device,
    private changed: () => void,
  ) {
    document.addEventListener("visibilitychange", this.seen);
    void this.hello();
  }
  end() {
    this.ended = true;
    clearTimeout(this.timer);
    this.leave();
    document.removeEventListener("visibilitychange", this.seen);
    this.engine().reach_end(this.device.id);
  }
  private seen = () => {
    clearTimeout(this.timer);
    if (document.hidden) {
      this.leave();
      this.engine().reach_end(this.device.id);
    } else void this.hello();
  };
  private get live() {
    return !this.ended && !document.hidden;
  }
  private stream(ask: object, on: (answer: any) => boolean) {
    const say = (text: string) => this.live && on(JSON.parse(text));
    return this.engine()
      .reach_ask(this.device.route, JSON.stringify(ask), say)
      .catch(() => "away");
  }
  private hearing = false;
  private async hello() {
    if (!this.live || this.hearing) return;
    this.hearing = true;
    const how = await this.stream({ ask: "hello" }, (a) => {
      if (a.say !== "allowed") {
        this.way = a.why === "not-yours" ? "not-yours" : "away";
        return false;
      }
      this.way = "here";
      this.wait = 1000;
      this.allowed = a;
      const look = this.lease("look");
      if (!look) this.numbers = undefined;
      else if (this.looking !== look.id) void this.look(look.id);
      if (!this.lease("run")) this.waiting = undefined;
      const { open } = this;
      const now = this.allowed!.runs.find((r) => r.id === open?.run.id);
      // What was followed to its end is no longer news.
      if (open && now && !open.whole) open.run = now;
      if (this.lease("run")) void this.pull();
      else {
        this.leave();
        if (open && !open.whole) open.over ??= sentence("no-lease");
      }
      this.changed();
      return true;
    });
    this.hearing = false;
    if (this.ended) return;
    // Nothing old is shown as if it were now.
    this.numbers = undefined;
    if (this.way !== "not-yours") this.way = how === "off" ? "off" : "away";
    this.allowed = undefined;
    this.changed();
    if (document.hidden) return;
    this.timer = window.setTimeout(() => void this.hello(), this.wait);
    this.wait = Math.min(this.wait * 2, 15_000);
  }
  private async look(lease: string) {
    this.looking = lease;
    await this.stream({ ask: "look", lease }, (a) => {
      if (a.say !== "pulse" || this.looking !== lease) return false;
      this.numbers = a;
      this.changed();
      return true;
    });
    if (this.looking === lease) this.looking = "";
  }
  lease = (may: Lease["may"]) =>
    this.allowed?.leases.find((l) => l.may === may);

  /** One question with one answer. Rejects with a sentence for the person. */
  private async ask(ask: object): Promise<any> {
    let answer: any;
    const how = await this.stream(ask, (a) => {
      answer = a;
      return false;
    });
    if (!answer) throw new Error(how === "off" ? OFF : AWAY);
    if (answer.say === "no") throw new Error(sentence(answer.why));
    return answer;
  }
  private runLease() {
    const l = this.lease("run");
    if (!l) throw new Error(sentence("no-lease"));
    return l;
  }
  /** Offers the key this phone has, or a new one, for approving here. */
  async setUp(fresh = false) {
    const kept = reachChoice();
    const usable = !fresh && kept.key?.origin === location.origin;
    const key = usable ? kept.key! : await makeKey();
    if (!keepReachChoice({ ...kept, key }))
      throw new Error(
        "This browser won’t remember that. Open Bloop from your Home Screen.",
      );
    await this.ask({ ask: "offer", key });
  }
  /** Asks the computer for the exact thing to approve. Nothing runs. */
  async review(words: string[], rules: Rules) {
    const lease = this.runLease();
    const made = await this.ask({
      ask: "propose",
      lease: lease.id,
      words,
      folder: lease.folders[0],
    });
    const card = readCard(made.card);
    const me = this.engine().code().split("@")[0];
    // It must be about this computer, this phone and what was typed.
    if (
      !card ||
      card.host !== this.device.id ||
      card.peer !== me ||
      card.lease !== lease.id ||
      JSON.stringify(card.args) !== JSON.stringify(words.slice(1))
    )
      throw new Error(sentence("card-changed"));
    const lasts = Math.min(Math.max(card.expires_at - card.made_at, 0), 300);
    this.waiting = { card, rules, ends: Date.now() + lasts * 1000 };
    this.changed();
  }
  async approve() {
    const { card, rules } = this.waiting!;
    const key = reachChoice().key;
    if (!key) throw new Error(sentence("unknown-key"));
    const approval = await approve(card, key);
    this.waiting = undefined;
    this.changed();
    const { run } = await this.ask({
      ask: "run",
      lease: card.lease,
      card,
      approval,
      rules,
    });
    this.follow({
      id: run,
      words: [card.program, ...card.args],
      folder: card.cwd,
      began: Date.now(),
      state: "running",
      code: null,
    });
  }
  async decline() {
    const card = this.waiting?.card;
    this.waiting = undefined;
    this.changed();
    // If this gets lost, the card still runs out by itself, unsigned.
    if (card)
      await this.ask({
        ask: "decline",
        lease: card.lease,
        nonce: card.nonce,
      }).catch(() => {});
  }
  /** The windows that may be seen. */
  windows = async (): Promise<Window[]> => {
    const l = this.lease("glass");
    if (!l) throw new Error(sentence("no-lease"));
    return (await this.ask({ ask: "windows", lease: l.id })).windows;
  };
  see = async (window: number, page: (m: Uint8Array<ArrayBuffer>) => void) => {
    const l = this.lease("glass");
    if (!l) throw new Error("no-lease");
    return this.engine().glass(this.device.route, l.id, window, page);
  };
  stop = (run: string) => this.ask({ ask: "stop", run });
  watchFile = (path: string) => {
    const l = this.runLease();
    const full = /^([/\\]|[A-Za-z]:)/.test(path);
    const slash = l.folders[0].includes("\\") ? "\\" : "/";
    return this.ask({
      ask: "watch",
      lease: l.id,
      path: full ? path : `${l.folders[0]}${slash}${path}`,
    });
  };
  /** Shows what a program wrote, from the start that is still there. */
  follow(run: Run) {
    this.leave();
    this.open = { run, text: "", from: 0, whole: false };
    this.changed();
    void this.pull();
  }
  shut() {
    this.leave();
    this.open = undefined;
    this.changed();
  }
  private leave() {
    clearTimeout(this.again);
    if (!this.following) return;
    this.following = undefined;
    this.engine().reach_leave();
  }
  /** Gets what is missing of the open output, and then what is new, unless that
      is under way. Whenever the computer is there again, `hello` calls this, so
      it goes on after the page was hidden or the line broke. */
  private async pull() {
    const [shown, lease] = [this.open, this.lease("run")];
    if (!shown || shown.whole || !lease || shown.refused === lease.id) return;
    if (!this.live || this.following) return;
    clearTimeout(this.again);
    // Each try is a new object, so that nothing late counts for the next one.
    const mine = (this.following = { ...shown });
    this.open = mine;
    await this.stream(
      { ask: "follow", run: mine.run.id, from: mine.from },
      (a) => {
        if (this.following !== mine) return false;
        if (a.say !== "output") {
          mine.refused = lease.id;
          mine.over = sentence(a.why);
          this.changed();
          return false;
        }
        mine.over = undefined;
        if (a.from > mine.from) {
          mine.cut = mine.text ? "middle" : (mine.cut ?? "start");
          if (mine.text) mine.text += "\n…\n";
        }
        mine.from = a.next;
        mine.text += a.text;
        // No more than a phone can show at once.
        if (mine.text.length > 200_000) {
          mine.text = mine.text.slice(-150_000);
          mine.cut ??= "start";
        }
        mine.run = a.run;
        mine.whole = a.run.state !== "running" && !a.more;
        this.changed();
        return !mine.whole;
      },
    );
    if (this.following !== mine) return;
    this.following = undefined;
    // If only this broke, `hello` has nothing new to say.
    this.again = window.setTimeout(() => void this.pull(), 2000);
  }
}
