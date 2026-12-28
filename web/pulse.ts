// Bloop Reach on the phone: what every device has with a computer (ui/far.ts), and
// beside it the agent there that asks this phone for a yes.
import { Far, sentence, type Lease, type Line, type Window } from "../ui/far";
import {
  approve,
  INSECURE,
  makeKey,
  readCard,
  readOpenCard,
  readTouchCard,
  wayOf,
  type Card,
  type Key,
  type TouchCard,
} from "./approve";
import { REACH_KEY } from "./keys";
import type { Device } from "./line";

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
/** An agent at the computer that waits for this phone's yes. Its words, and
    those of windows, may say anything. */
export type Agent = {
  name: string;
  state: "away" | "working" | "waiting" | "paused";
  says: string;
  window: Window | null;
  card: { kind: string; card: unknown } | null;
  steps: { at: number; what: string; text: string }[];
  /** What runs for it, until it has ended. */
  runs?: AgentRun[];
};
export type AgentRun = {
  id: string;
  program: string;
  began: number;
  state: "running" | "stopping";
};
export type Allowed = {
  agent?: Agent | null;
  leases: Lease[];
  approves: "yes" | "waiting" | "no";
  runs: Run[];
  notices: Notice[];
};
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

/** The same reasons, where an agent asked and not the person: a yes counts
    once, so only the agent can ask again. */
const AGENT: Record<string, string> = {
  ...Object.fromEntries(
    ["unknown-card", "card-used", "card-expired", "card-changed"].map((why) => [
      why,
      "The agent no longer waits for that. Let it ask again.",
    ]),
  ),
  // The yes was used up, and nothing came of it.
  "too-many-running":
    "Four programs run already, so this one was not started. Stop one, then let the agent ask again.",
  "program-changed":
    "That program changed after the agent asked, so it was not started. Let the agent ask again.",
  "outside-folders":
    "The folder for that is gone or was moved, so nothing was started. Let the agent ask again.",
  "could-not-start":
    "The computer could not start that program, so nothing ran. Let the agent ask again.",
  "partly-done":
    "It clicked there but did not type. Look at the window before you go on.",
  "maybe-done":
    "Only a part of that may have been done. Look at the window before you go on.",
  "person-came":
    "Somebody is using that computer, so nothing was done. Let the agent ask again.",
  behind:
    "Another window is in front of that one, so nothing was done. Move it away on the computer, then let the agent ask again.",
  failed: "The computer could not do that. Let the agent ask again.",
};
/** What an agent waits for. */
export type Asked = { ends: number; nonce: string } & (
  | { kind: "run"; card: Card }
  | { kind: "touch"; card: TouchCard }
  /** Not one this phone can show, so not one to approve. */
  | { kind: "odd" }
);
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
/** The phone's side of the line: its engine, and its key. */
const lineTo = (engine: () => Asker, device: Device): Line => ({
  ask: (ask, on) =>
    engine().reach_ask(device.route, JSON.stringify(ask), (text) =>
      on(JSON.parse(text)),
    ),
  end: () => engine().reach_end(device.id),
  see: (lease, window, page) =>
    engine().glass(device.route, lease, window, page),
  async key(fresh) {
    const kept = reachChoice();
    const usable = !fresh && kept.key?.origin === location.origin;
    const key = usable ? kept.key! : await makeKey();
    if (!keepReachChoice({ ...kept, key }))
      throw new Error(
        "This browser won’t remember that. Open Bloop from your Home Screen.",
      );
    return key;
  },
  async sign(x) {
    const card = readOpenCard(x) ?? readCard(x);
    // It must be about this computer and this phone.
    if (
      !card ||
      card.host !== device.id ||
      card.peer !== engine().code().split("@")[0]
    )
      throw new Error(sentence("card-changed"));
    const key = reachChoice().key;
    if (!key) throw new Error(sentence("unknown-key"));
    return approve(card, key);
  },
  never: wayOf(location) ? undefined : INSECURE,
});

export class Pulse extends Far<Allowed> {
  /** What the agent there waits for. */
  asked?: Asked;
  /** The program whose output is open, and that output. */
  open?: Shown;
  /** The one output being followed. */
  private following?: Shown;
  private again = 0;
  constructor(
    private engine: () => Asker,
    device: Device,
    changed: () => void,
  ) {
    super(lineTo(engine, device), device, changed);
  }
  protected heard() {
    this.hearAgent();
    const { open } = this;
    const now = this.allowed!.runs.find((r) => r.id === open?.run.id);
    // What was followed to its end is no longer news.
    if (open && now && !open.whole) open.run = now;
    if (this.lease("run")) void this.pull();
    else {
      this.leave();
      if (open && !open.whole) open.over ??= sentence("no-lease");
    }
  }
  protected lost() {
    this.asked = undefined;
  }
  private runLease() {
    const l = this.lease("run");
    if (!l) throw new Error(sentence("no-lease"));
    return l;
  }
  /** Keeps what the agent waits for, with the time it has by this phone's own
      clock from when it came. */
  private hearAgent() {
    const asks = this.allowed!.agent?.card;
    if (!asks) return void (this.asked = undefined);
    const card =
      asks.kind === "run"
        ? readCard(asks.card)
        : asks.kind === "touch"
          ? readTouchCard(asks.card)
          : undefined;
    const nonce = String((asks.card as Card)?.nonce);
    if (this.asked?.nonce === nonce) return;
    if (!card || card.host !== this.device.id)
      this.asked = { kind: "odd", nonce, ends: 0 };
    else {
      const lasts = Math.min(Math.max(card.expires_at - card.made_at, 0), 300);
      const ends = Date.now() + lasts * 1000;
      this.asked =
        "touch" in card
          ? { kind: "touch", nonce, ends, card }
          : { kind: "run", nonce, ends, card };
    }
  }
  /** Signs what the agent waits for, which is what is shown and nothing else. */
  async approveAgent(asked: Asked) {
    const lease = this.runLease().id;
    const key = reachChoice().key;
    if (!key) throw new Error(sentence("unknown-key"));
    if (asked.kind === "odd") throw new Error(AGENT["card-changed"]);
    const approval = await approve(asked.card, key);
    const { nonce } = asked;
    await this.ask({ ask: "agent-approve", lease, nonce, approval }, AGENT);
  }
  declineAgent = ({ nonce }: Asked) =>
    this.ask({ ask: "agent-decline", lease: this.runLease().id, nonce }, AGENT);
  /** Takes over from the agent, or lets it go on. */
  pauseAgent = (on: boolean) =>
    this.ask({ ask: "agent-pause", lease: this.runLease().id, on });
  /** Hands the agent one picture of a window, with a question about it. */
  showAgent = (window: number, text: string) => {
    const l = this.lease("all") ?? this.lease("glass");
    if (!l) throw new Error(sentence("no-lease"));
    return this.ask({ ask: "agent-show", lease: l.id, window, text });
  };
  stop = (run: string) => this.ask({ ask: "stop", run });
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
  protected leave() {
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
