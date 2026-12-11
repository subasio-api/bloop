import { MAX_FAILS, MAX_PEERS } from '@bloop/shared';
import { JoinLimiter, RateLimiter, canLock, newHostToken } from './hostRules.ts';

/** Why the host turns a device away (the Worker's error codes). */
export type Refusal = 'denied' | 'kicked' | 'room-locked' | 'rate-limited' | 'full';

/** What the host remembers about its room across reloads (the Worker kept it in its storage). */
export interface HostState {
  token: string;
  approved: string[];
  /** Wrong codes since the spoken words last changed. */
  fails: number;
  locked: boolean;
  /** When the spoken words changed after wrong codes (ms), within the last ROTATION_WINDOW_MS. */
  rotations: number[];
}

export interface HostMemory {
  load(): HostState | undefined;
  save(s: HostState): void;
}

/** All newcomers together, from any number of keys, may knock this often. */
const ALL_JOINS = 30;
const SAVE_EVERY_MS = 60_000;
/** Three word changes within this long pause spoken joins until it has passed since the first. */
export const ROTATION_WINDOW_MS = 10 * 60_000;
const MAX_ROTATIONS = 3;
/** Lobby questions (someone with the spoken code asking for the secret): per key, and from everyone. */
const ASKS_PER_KEY = 10;
const ALL_ASKS = 60;

/**
 * The host's side of the door, as the Worker enforced it: the token that proves the host, who it
 * let in, the lock, room size, and how fast newcomers may knock. Wrong codes never lock the room:
 * three change its spoken words (`wrongCode` says so; links keep working, they carry the secret), and
 * three changes within ten minutes pause spoken joins until ten minutes after the first. Remembered
 * across reloads through `HostMemory`.
 */
export class Keeper {
  private perSender = new JoinLimiter();
  private everyone = new RateLimiter(ALL_JOINS, 60_000);
  private askers = new JoinLimiter(ASKS_PER_KEY);
  private allAsks = new RateLimiter(ALL_ASKS, 60_000);
  private savedAt = 0;
  private approved: Set<string>;

  private constructor(
    private readonly s: HostState,
    private readonly memory: HostMemory,
  ) {
    this.approved = new Set(s.approved);
  }

  /** A new room: a new token, and nothing remembered. */
  static create(memory: HostMemory, now = Date.now()): Keeper {
    const k = new Keeper(
      { token: newHostToken(), approved: [], fails: 0, locked: false, rotations: [] },
      memory,
    );
    k.save(now);
    return k;
  }

  /** Back with a token: the host again only if this device made this room with exactly that token. */
  static resume(offered: unknown, memory: HostMemory): Keeper | undefined {
    const s = memory.load();
    return s && canLock(s.token, offered) ? new Keeper(s, memory) : undefined;
  }

  get token() {
    return this.s.token;
  }

  get isLocked() {
    return this.s.locked;
  }

  owns(offered: unknown) {
    return canLock(this.s.token, offered);
  }

  isApproved(id: string) {
    return this.approved.has(id);
  }

  /**
   * A device the host has not met in this session knocks. Returns why it can't come in, or
   * undefined (then it waits for Allow, unless it was let in before). `others` is how many devices
   * are in the room besides the host.
   */
  arrival(id: string, sender: string, others: number, now: number): Refusal | undefined {
    const known = this.approved.has(id);
    // Both counted, so a flood can't use up one key's allowance and then switch keys.
    if (!known && !(this.everyone.allow(now) && this.perSender.allow(sender, now)))
      return 'rate-limited';
    if (others + 1 >= MAX_PEERS) return 'full';
    if (this.s.locked && !known) return 'room-locked';
    return undefined;
  }

  approve(id: string): boolean {
    if (this.approved.has(id)) return false;
    this.approved.add(id);
    this.save();
    return true;
  }

  setLocked(on: boolean) {
    this.s.locked = on;
    this.save();
  }

  /**
   * A wrong code was reported. The third since the words last changed changes them: true then, and
   * the caller picks new words. It never locks the room.
   */
  wrongCode(now: number): boolean {
    this.s.fails++;
    const rotate = this.s.fails >= MAX_FAILS;
    if (rotate) {
      this.s.fails = 0;
      this.s.rotations = [...this.recent(now), now];
    }
    this.save(now);
    return rotate;
  }

  /** Until when spoken joins are paused (ms), or undefined while they are open. */
  spokenPausedUntil(now: number): number | undefined {
    const recent = this.recent(now);
    return recent.length >= MAX_ROTATIONS ? recent[0] + ROTATION_WINDOW_MS : undefined;
  }

  /** Someone with the spoken code asks for the room's secret: may the host answer? */
  mayAnswer(sender: string, now: number): boolean {
    if (this.spokenPausedUntil(now) !== undefined) return false;
    return this.allAsks.allow(now) && this.askers.allow(sender, now);
  }

  /** While hosting: keep the memory fresh so it outlives a short absence. */
  tick(now: number) {
    if (now - this.savedAt >= SAVE_EVERY_MS) this.save(now);
  }

  private recent(now: number) {
    return this.s.rotations.filter((t) => now - t < ROTATION_WINDOW_MS);
  }

  private save(now = Date.now()) {
    this.savedAt = now;
    this.memory.save({ ...this.s, approved: [...this.approved] });
  }
}
