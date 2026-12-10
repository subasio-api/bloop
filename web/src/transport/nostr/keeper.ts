import { MAX_FAILS, MAX_PEERS } from '@bloop/shared';
import { JoinLimiter, RateLimiter, canLock, newHostToken } from './hostRules.ts';

/** Why the host turns a device away (the Worker's error codes). */
export type Refusal = 'denied' | 'kicked' | 'room-locked' | 'locked' | 'rate-limited' | 'full';

/** What the host remembers about its room across reloads (the Worker kept it in its storage). */
export interface HostState {
  token: string;
  approved: string[];
  fails: number;
  locked: boolean;
}

export interface HostMemory {
  load(): HostState | undefined;
  save(s: HostState): void;
}

/** All newcomers together, from any number of keys, may knock this often. */
const ALL_JOINS = 30;
const SAVE_EVERY_MS = 60_000;

/**
 * The host's side of the door, as the Worker enforced it: the token that proves the host, who it
 * let in, the lock, wrong-code reports (three and the room takes nobody new), room size, and how
 * fast newcomers may knock. Remembered across reloads through `HostMemory`.
 */
export class Keeper {
  private perSender = new JoinLimiter();
  private everyone = new RateLimiter(ALL_JOINS, 60_000);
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
    const k = new Keeper({ token: newHostToken(), approved: [], fails: 0, locked: false }, memory);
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
    if (this.s.fails >= MAX_FAILS) return 'locked';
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

  /** A member reports a wrong code from someone. */
  wrongCode() {
    this.s.fails++;
    this.save();
  }

  /** While hosting: keep the memory fresh so it outlives a short absence. */
  tick(now: number) {
    if (now - this.savedAt >= SAVE_EVERY_MS) this.save(now);
  }

  private save(now = Date.now()) {
    this.savedAt = now;
    this.memory.save({ ...this.s, approved: [...this.approved] });
  }
}
