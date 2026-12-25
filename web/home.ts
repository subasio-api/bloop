// When the phone stops waiting on the owner's own relay and waits on the
// public ones instead, while the page runs. The same rule as the desktop
// (`protocol::HomeWatch`): only after the own relay has been unreachable for a
// while, and only when nothing would be interrupted. Kept apart from the
// engine's loader so it can be checked with stubs and a fake clock.

/** How long the own relay may stay unreachable before the phone moves. The
    desktop's `OWN_DROP_WAIT`. */
export const OWN_DROP_WAIT = 45_000;
/** How often the page looks. The desktop's watch does the same. */
export const HOME_CHECK = 5_000;
/** How long a phone on the public relays waits before it first tries the own
    relay again, and the longest wait after repeated misses. The desktop's
    `OWN_RETRY_FIRST` and `OWN_RETRY_MAX`. */
export const OWN_RETRY_FIRST = 60_000;
export const OWN_RETRY_MAX = 30 * 60_000;
let dropWait = OWN_DROP_WAIT;
let checkEvery = HOME_CHECK;
let retryFirst = OWN_RETRY_FIRST;
/** Only the offline browser checks (mock-app.html) shorten these, so a check
    need not wait most of a minute. */
export function limitHomeWait(drop: number, check: number, retry = OWN_RETRY_FIRST) {
  dropWait = drop;
  checkEvery = check;
  retryFirst = retry;
}
export const homeCheckEvery = () => checkEvery;

/** Transfer states that are over. A phone's transfers live only inside the
    engine that runs them (none are saved across a restart, unlike the
    desktop's), so any other state stops a move: sending, receiving, asking,
    waiting to retry, or a request the person has not answered. */
const ENDED = new Set(["Complete", "Failed", "Canceled", "Declined", "Withdrawn"]);
export const blocksPhoneMove = (state: string) => !ENDED.has(state);

export class HomeWatch {
  private lost?: number;
  /** True when the phone should move now. A brief drop that recovers starts
      the wait again; a busy phone only delays the move, keeping the time of
      the drop. Any home but "own" never moves. */
  observe(home: string, connected: boolean, busy: boolean, now: number) {
    if (home !== "own" || connected) {
      this.lost = undefined;
      return false;
    }
    this.lost ??= now;
    return !busy && now - this.lost >= dropWait;
  }
  get lostSince() {
    return this.lost;
  }
}

/** When a phone on the public relays because its own relay was not reached
    ("fallback") tries the own relay again: a while after falling back, then
    twice as long after each miss, up to `OWN_RETRY_MAX`. Never while busy.
    Any other home resets it. The desktop's `protocol::OwnRetry`. */
export class OwnRetry {
  private next?: number;
  private wait = 0;
  due(home: string, busy: boolean, now: number) {
    if (home !== "fallback") {
      this.next = undefined;
      this.wait = 0;
      return false;
    }
    if (this.next === undefined) {
      this.wait = retryFirst;
      this.next = now + retryFirst;
    }
    return !busy && now >= this.next;
  }
  /** The own relay did not answer: wait twice as long. */
  missed(now: number) {
    this.wait = Math.max(retryFirst, Math.min(this.wait * 2, OWN_RETRY_MAX));
    this.next = now + this.wait;
  }
  /** It answered, but something began meanwhile: try after the first wait. */
  soon(now: number) {
    this.wait = retryFirst;
    this.next = now + retryFirst;
  }
  get nextTry() {
    return this.next;
  }
}

/** What the page reads from an engine. An engine built before these existed
    has no `connected`, and never moves. */
export function homeOf(
  engine: unknown,
): { home: string; connected: boolean } | undefined {
  const e = engine as { home?(): unknown; connected?(): unknown } | null;
  if (typeof e?.home !== "function" || typeof e.connected !== "function")
    return undefined;
  const home = e.home();
  return typeof home === "string"
    ? { home, connected: e.connected() === true }
    : undefined;
}

/** What the phone says about the relay it waits on, or "" for nothing. Only
    "fallback" is worth a line: this build has the owner's relay, and it was not
    reached at start or was lost for a while since. The public relays are the
    normal case for every other build, and the device rows already say when a
    computer is only reachable slowly. The desktop's Settings says the same
    (`relayText` / `relayDetail` in ui/settings-panel.tsx). */
export function relayNotice(home: string | undefined): string {
  return home === "fallback"
    ? "Your relay can’t be reached, so far-away transfers use the slower public relay. Bloop keeps trying yours and goes back to it when nothing is moving."
    : "";
}

/** "back": returned to the own relay. "missed": it still did not answer, so
    the running engine stays. */
export type Move = "stay" | "moved" | "kept" | "failed" | "back" | "missed";
type Rig<E> = {
  engine(): E;
  /** Would moving now interrupt a transfer? */
  busy(): boolean;
  /** Start a new engine, same identity, on the public relays. */
  open(): Promise<E>;
  /** Start a new engine, same identity, that tries the own relay first, as
      opening the page does. Without it the phone never goes back. */
  reopen?(): Promise<E>;
  /** Use `next` from now on. The old engine is the caller's to close. */
  swap(next: E): void;
};
/** Replaces the engine when `HomeWatch` says so. The new one starts on the
    public relays straight away. While there, `OwnRetry` tries the own relay
    beside the running engine, and swaps only when the new engine settled on
    it and nothing began meanwhile. */
export class HomeMover<E> {
  private watch = new HomeWatch();
  private retry = new OwnRetry();
  private moving = false;
  constructor(private rig: Rig<E>) {}
  async check(now: number): Promise<Move> {
    if (this.moving) return "stay";
    const seen = homeOf(this.rig.engine());
    if (!seen) return "stay";
    const busy = this.rig.busy();
    if (this.rig.reopen && this.retry.due(seen.home, busy, now)) return this.back(now);
    if (!this.watch.observe(seen.home, seen.connected, busy, now)) return "stay";
    this.moving = true;
    const old = this.rig.engine();
    try {
      let next: E;
      try {
        next = await this.rig.open();
      } catch {
        // Keep the engine that runs; wait a full while before trying again.
        this.watch = new HomeWatch();
        return "failed";
      }
      // Something began while the new engine started, or the own relay came
      // back: keep the running engine, and close the new one unused.
      const again = homeOf(old);
      if (this.rig.busy() || !again || again.connected || this.rig.engine() !== old) {
        void shut(next);
        return "kept";
      }
      this.rig.swap(next);
      this.watch = new HomeWatch();
      void shut(old);
      return "moved";
    } finally {
      this.moving = false;
    }
  }
  /** Start again on the relays chosen now (the person changed their relay):
      a second engine that tries the own relay first, swapped in only when
      nothing is moving. "busy": a transfer would be interrupted, nothing
      started. "moving": a move is under way. "failed": the new engine did not
      start, or this rig cannot start one. "kept": something began while it
      started. In every case but "restarted" the running engine stays. */
  async restart(): Promise<"restarted" | "busy" | "moving" | "failed" | "kept"> {
    if (this.moving) return "moving";
    if (this.rig.busy()) return "busy";
    if (!this.rig.reopen) return "failed";
    this.moving = true;
    const old = this.rig.engine();
    try {
      let next: E;
      try {
        next = await this.rig.reopen();
      } catch {
        return "failed";
      }
      if (this.rig.busy() || this.rig.engine() !== old) {
        void shut(next);
        return "kept";
      }
      this.rig.swap(next);
      // A new start: the watch and the retry plan begin from its home.
      this.watch = new HomeWatch();
      this.retry = new OwnRetry();
      void shut(old);
      return "restarted";
    } finally {
      this.moving = false;
    }
  }
  /** Try the own relay with a second engine; the running one keeps working. */
  private async back(now: number): Promise<Move> {
    this.moving = true;
    const old = this.rig.engine();
    try {
      let next: E;
      try {
        next = await this.rig.reopen!();
      } catch {
        this.retry.missed(now);
        return "failed";
      }
      // It did not settle on the own relay: keep the running engine.
      if (homeOf(next)?.home !== "own") {
        void shut(next);
        this.retry.missed(now);
        return "missed";
      }
      // A transfer began, or the engine changed, while it started.
      if (this.rig.busy() || this.rig.engine() !== old) {
        void shut(next);
        this.retry.soon(now);
        return "kept";
      }
      this.rig.swap(next);
      this.watch = new HomeWatch();
      this.retry = new OwnRetry();
      void shut(old);
      return "back";
    } finally {
      this.moving = false;
    }
  }
}
async function shut(engine: unknown) {
  const e = engine as { close?(): Promise<void> } | null;
  try {
    if (typeof e?.close === "function") await e.close();
  } catch {
    // Already closed: nothing left to stop.
  }
}
