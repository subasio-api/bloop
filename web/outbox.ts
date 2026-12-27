// When the phone takes waiting messages to a computer: at once when something
// is written or the computer shows itself, otherwise less and less often. Kept
// apart from the engine and the store, so it can be checked with stubs.

export const FIRST = 30_000;
export const SLOWEST = 10 * 60_000;

type Rig = {
  /** Something waits for this computer, and messages may go there. */
  waiting(id: string): boolean;
  /** Take it there. "done", "away", or why the computer does not take it. */
  hand(id: string): Promise<string>;
};
type Try = {
  running: boolean;
  /** Something new was written, or the computer showed itself, meanwhile. */
  again: boolean;
  wait: number;
  away: boolean;
  timer?: ReturnType<typeof setTimeout>;
};
export class Outbox {
  private tries = new Map<string, Try>();
  private ended = false;
  constructor(private rig: Rig) {}
  /** Something new waits for it, or the page is on screen again. */
  kick(id: string) {
    const t = this.of(id);
    t.wait = FIRST;
    if (t.running) t.again = true;
    else void this.run(id, t);
  }
  /** It is there right now. One that said no is not asked again for that. */
  shown(id: string) {
    const t = this.tries.get(id);
    if (!t || t.running || t.away) this.kick(id);
  }
  end() {
    this.ended = true;
    for (const t of this.tries.values()) clearTimeout(t.timer);
    this.tries.clear();
  }
  private of(id: string) {
    let t = this.tries.get(id);
    if (!t) {
      t = { running: false, again: false, wait: FIRST, away: true };
      this.tries.set(id, t);
    }
    return t;
  }
  private async run(id: string, t: Try) {
    clearTimeout(t.timer);
    if (this.ended || !this.rig.waiting(id)) return;
    t.running = true;
    let end: string;
    do {
      t.again = false;
      // A store or an engine that failed is tried again later as well.
      end = await this.rig.hand(id).catch(() => "away");
    } while (t.again && end === "done" && !this.ended);
    t.running = false;
    t.away = end === "away" || end === "done";
    if (this.ended || !this.rig.waiting(id)) return;
    // What was written during a try that failed gets a try of its own soon.
    const wait = t.again ? 1000 : t.wait;
    if (!t.again) t.wait = Math.min(t.wait * 2, SLOWEST);
    t.timer = setTimeout(() => void this.run(id, t), wait);
  }
}
