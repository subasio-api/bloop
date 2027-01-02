// Another computer in Bloop Reach, for the phone and for a computer: what it allows
// here, how it is doing, its lock, and the conversation with it. It exists while its
// page is open and on screen, and asks nothing otherwise.
import { Room } from "./room";

export type Lease = {
  id: string;
  may: "all" | "look" | "run" | "glass";
  until: number;
  folders: string[];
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
/** A window of the computer that is not private. */
export type Window = { id: number; app: string; title: string };

/** What it says to `hello`. A phone hears more, see web/pulse.ts. */
export type Hello = {
  leases: Lease[];
  approves: "yes" | "waiting" | "no";
  /** Whether all of its screen may be seen. Missing where it can't show that. */
  screen?: boolean;
};
/** A window as it is, until freed. */
export type Seen = { say(text: string): void; free(): void };

/** How this device talks with the computer, and says yes as the person. */
export type Line = {
  /** Tells how it ended: `done`, `away` or `off`. */
  ask(ask: object, on: (answer: any) => boolean): Promise<string>;
  /** Hangs up. */
  end(): void;
  see(
    lease: string,
    window: number,
    page: (m: Uint8Array<ArrayBuffer>) => void,
  ): Promise<Seen>;
  /** The key that says yes here, or a new one. Rejects with a sentence. */
  key(fresh: boolean): Promise<object>;
  /** Makes sure that it is the person, and says yes to exactly this. */
  sign(card: unknown): Promise<object>;
  /** Why nobody can say yes here, if so. */
  never?: string;
};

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
  "too-many-running": "Too much runs already. Stop one first.",
  "program-not-found":
    "The computer has no such program in its usual places. Type its full path.",
  "outside-folders":
    "That is not in the folder this phone may use. Choose one inside it.",
  text: "That has characters nobody can see. Type it again by hand.",
  "bad-pattern": "The computer can’t look for those words. Try simpler ones.",
  "program-changed": "The program changed since you saw it. Try again.",
  "card-expired": "That took more than five minutes. Try again.",
  "card-used":
    "That command was answered already. Review it again to run it once more.",
  "card-changed": "The command changed on the way. Try again.",
  "unknown-card": "The computer no longer waits for that. Try again.",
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
  person: "Somebody is using that computer right now. Try again in a moment.",
  changed:
    "That window changed, so nothing was done. The agent has to look again.",
  private:
    "That window shows something private now, so nothing was done there.",
  gone: "That window is closed. Choose another one.",
  "not-usable-now":
    "That can’t be used right now, so nothing was done. The agent has to look again.",
  paused: "The agent is stopped, so nothing was done. Let it go on first.",
  behind:
    "Another window is in front of that one. Move it away on the computer, then try again.",
  "hands-not-allowed":
    "The computer doesn’t let Bloop use its windows. Allow Bloop there, in its settings under Accessibility.",
  audit: "The computer can’t keep its record. Open Reach there.",
  locked: "It locked itself. Unlock it again.",
  "no-folder": "There is no such folder, or it can’t be used.",
  "not-taken": "That program takes no more typing.",
  "no-model": "The AI is not set up there yet.",
  "model-broken":
    "Ollama has that model but can’t start it. Choose another one, or get it again in Ollama.",
  "no-room": "There is not enough free space for that.",
  "nothing-to-undo": "There is nothing left to undo.",
  "not-removed": "That could not be deleted. Delete it in Ollama there.",
  "not-understood":
    "Bloop on that computer is too old for this. Update it there.",
  "no-whole-screen":
    "That computer can’t show its screen right now. Turn its screen on, or update Bloop there.",
  "no-codec":
    "The two computers have no kind of video in common. Update Bloop on both.",
  "ask-screen":
    "The whole screen is not allowed yet. On that computer, open Bloop, go to Reach, choose Details beside this one, then Allow the whole screen.",
  "screen-busy": "Another device uses that computer right now. End that first.",
  "screen-broken":
    "That computer could not go on showing its screen. Connect again.",
  window: "The window could not be opened here. Connect again.",
  busy: "The computer is busy with other requests. Try again in a moment.",
};
export const sentence = (why: string) =>
  WHY[why] ?? "The computer refused this. Open Reach there, then try again.";
export const AWAY =
  "The computer can’t be reached. Open Bloop on it, then try again.";
export const OFF =
  "Reach is off on that computer. Turn it on there, under Reach.";

/** A card is good for five minutes. An old one is not worth a tap. */
const FRESH = 240_000;

export class Far<H extends Hello = Hello> {
  way: "asking" | "here" | "away" | "off" | "not-yours" = "asking";
  allowed?: H;
  numbers?: Numbers;
  /** The conversation, while everything is allowed. It has its own lock. */
  room?: Room;
  protected ended = false;
  private card?: { card: unknown; at: number };
  private looking = "";
  private timer = 0;
  private wait = 1000;
  private hearing = false;
  constructor(
    readonly line: Line,
    readonly device: { id: string; name: string },
    protected changed: () => void,
  ) {
    document.addEventListener("visibilitychange", this.seen);
    // Not before whoever extends this is ready, too.
    queueMicrotask(() => void this.hello());
  }
  end() {
    this.ended = true;
    clearTimeout(this.timer);
    this.leave();
    this.room?.end();
    document.removeEventListener("visibilitychange", this.seen);
    this.line.end();
  }
  /** Lets go of whatever goes on beside `hello`. */
  protected leave() {}
  /** Something new was allowed or happened there. */
  protected heard() {}
  /** Nothing there is known any more. */
  protected lost() {}
  private seen = () => {
    clearTimeout(this.timer);
    if (document.hidden) {
      this.leave();
      this.line.end();
    } else {
      void this.hello();
      void this.room?.hear();
    }
  };
  protected get live() {
    return !this.ended && !document.hidden;
  }
  protected async stream(ask: object, on: (answer: any) => boolean) {
    if (!this.live) return "away";
    return this.line.ask(ask, (a) => this.live && on(a)).catch(() => "away");
  }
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
      this.meet();
      this.heard();
      this.changed();
      return true;
    });
    this.hearing = false;
    if (this.ended) return;
    // Nothing old is shown as if it were now.
    this.numbers = undefined;
    if (this.way !== "not-yours") this.way = how === "off" ? "off" : "away";
    this.allowed = undefined;
    this.lost();
    this.changed();
    if (document.hidden) return;
    this.timer = window.setTimeout(() => void this.hello(), this.wait);
    this.wait = Math.min(this.wait * 2, 15_000);
  }
  /** Makes the conversation fit what is allowed now. */
  private meet() {
    const all = this.lease("all");
    if (this.room?.way.lease !== all?.id) {
      this.room?.end();
      this.room = undefined;
      this.card = undefined;
    }
    if (all && !this.room)
      this.room = new Room(
        {
          lease: all.id,
          sentence,
          ask: (ask) => this.answer(ask),
          stream: (ask, on) => this.stream(ask, on),
          sign: (card) => this.line.sign(card),
        },
        () => {
          this.tend();
          this.changed();
        },
      );
    this.tend();
  }
  /** What is only there while it is open, and what a tap on Unlock needs. */
  private tend() {
    const { room } = this;
    const look =
      room?.state === "open" ? room.way.lease : this.lease("look")?.id;
    if (!look) this.numbers = undefined;
    else if (this.looking !== look) void this.look(look);
    if (room?.state === "open") this.card = undefined;
    else if (this.locked && !this.card) {
      this.card = { card: undefined, at: Date.now() };
      void this.newCard().catch(() => (this.card = undefined));
    }
  }
  /** It waits for the person to say that it is them. */
  get locked() {
    return (
      this.room?.state === "shut" &&
      this.room.why === "locked" &&
      this.allowed?.approves === "yes"
    );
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

  /** One question, and its answer whatever that is. */
  private async answer(ask: object): Promise<any> {
    let answer: any;
    const how = await this.stream(ask, (a) => {
      answer = a;
      return false;
    });
    if (!answer) throw new Error(how === "off" ? OFF : AWAY);
    return answer;
  }
  /** One question with one answer. Rejects with a sentence for the person. */
  protected async ask(
    ask: object,
    words: Record<string, string> = {},
  ): Promise<any> {
    const answer = await this.answer(ask);
    if (answer.say === "no")
      throw new Error(words[answer.why] ?? sentence(answer.why));
    return answer;
  }
  /** Offers the key this device has, or a new one, for saying yes here. */
  async setUp(fresh = false) {
    await this.ask({ ask: "offer", key: await this.line.key(fresh) });
    this.card = undefined;
    this.tend();
  }
  private async newCard() {
    const lease = this.lease("all")?.id;
    if (!lease) throw new Error(sentence("no-lease"));
    const { card } = await this.ask({ ask: "unlock-card", lease });
    this.card = { card, at: Date.now() };
    return card;
  }
  /** The person says that it is them. A phone asks for a face only right after a
      tap, so the card is there before that. */
  async unlock() {
    const ready = this.card;
    this.card = undefined;
    const card =
      ready?.card && Date.now() - ready.at < FRESH
        ? ready.card
        : await this.newCard();
    this.card = undefined;
    const approval = await this.line.sign(card);
    const lease = this.lease("all")?.id;
    await this.ask({ ask: "unlock", lease, card, approval });
    if (this.room) {
      this.room.state = "asking";
      void this.room.hear();
    }
  }
  /** What windows are seen under. */
  private get glass() {
    const l = this.lease("all") ?? this.lease("glass");
    return l?.id;
  }
  /** The windows that may be seen. */
  windows = async (): Promise<Window[]> => {
    if (!this.glass) throw new Error(sentence("no-lease"));
    return (await this.ask({ ask: "windows", lease: this.glass })).windows;
  };
  see = async (window: number, page: (m: Uint8Array<ArrayBuffer>) => void) => {
    if (!this.glass) throw new Error("no-lease");
    return this.line.see(this.glass, window, page);
  };
}
