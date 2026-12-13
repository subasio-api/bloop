import type { RoomCode } from '@bloop/shared';

/**
 * Rooms this device was in, kept on this device only (never sent anywhere), so the person can go
 * back to one, rename it, pin it, or forget it. Only rooms with their secret are kept (a link's
 * strength), and never a 1-on-1's or an offline pairing's code. The rules here are pure; the
 * database is `rooms.ts`, loaded on first use.
 */
export interface SavedRoom {
  /** The room's number (public; the relays see it). The list's key. */
  roomId: string;
  /** The two words. */
  password: string;
  /** The room's 128-bit secret (base64url). */
  roomSecret: string;
  /** What the person calls it; empty until they rename it (the code is shown then). */
  name: string;
  /** When it was pinned (pinned rooms come first, newest pin first); missing when not pinned. */
  pinnedAt?: number;
  /** When this device was last in it. */
  usedAt: number;
}

/** Most rooms kept: past this, the least recently used ones that aren't pinned are forgotten. */
export const MAX_ROOMS = 30;
/** Longest name kept. */
export const MAX_NAME = 40;

export const codeOf = (r: SavedRoom): RoomCode => ({ nameplate: r.roomId, password: r.password, secret: r.roomSecret });

/** The list as shown: pinned first (newest pin first), then the most recently used. */
export function ordered(list: readonly SavedRoom[]): SavedRoom[] {
  return [...list].sort((a, b) => {
    if ((a.pinnedAt !== undefined) !== (b.pinnedAt !== undefined)) return a.pinnedAt !== undefined ? -1 : 1;
    if (a.pinnedAt !== undefined && b.pinnedAt !== undefined && a.pinnedAt !== b.pinnedAt) return b.pinnedAt - a.pinnedAt;
    return b.usedAt - a.usedAt;
  });
}

/** `old` (if any) after being in `code` at `now`: its name and pin stay, the words and secret are the room's now. */
export function visited(old: SavedRoom | undefined, code: RoomCode, now: number): SavedRoom | undefined {
  if (!code.secret) return old;
  return {
    roomId: code.nameplate,
    password: code.password,
    roomSecret: code.secret,
    name: old?.name ?? '',
    ...(old?.pinnedAt !== undefined ? { pinnedAt: old.pinnedAt } : {}),
    usedAt: now,
  };
}

/** The room ids to forget so that at most `max` are kept: never a pinned one. */
export function overflow(list: readonly SavedRoom[], max = MAX_ROOMS): string[] {
  const loose = list.filter((r) => r.pinnedAt === undefined).sort((a, b) => b.usedAt - a.usedAt);
  const room = Math.max(0, max - (list.length - loose.length));
  return loose.slice(room).map((r) => r.roomId);
}

/** A name as kept: one line, trimmed, at most MAX_NAME characters. */
export const cleanName = (name: string) => name.replace(/\s+/g, ' ').trim().slice(0, MAX_NAME);
