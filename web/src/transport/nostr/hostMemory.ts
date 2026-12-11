import { EMPTY_MS } from '@bloop/shared';
import type { HostMemory, HostState } from './keeper.ts';

const KEY = 'bloop-room:';
/** The host's token itself is kept a day, so a host away longer than EMPTY_MS is still the host. */
const TOKEN_MS = 24 * 60 * 60 * 1000;

const strings = (v: unknown) =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];

/**
 * The host's memory of its room on this device, under the backend's name and the room's topic (never
 * the code), as `room` (`nostr:<topic>`: each backend keeps its own room and token). Like the
 * Worker's room, who was let in, the lock, wrong codes and word changes are forgotten once nobody has kept them
 * fresh for EMPTY_MS.
 */
export function storedHostMemory(
  room: string,
  storage: () => Storage = () => localStorage,
  now: () => number = Date.now,
): HostMemory {
  const key = KEY + room;
  return {
    load() {
      try {
        const raw = storage().getItem(key);
        if (!raw) return undefined;
        const s = JSON.parse(raw) as Partial<HostState> & { at?: number };
        const age = now() - (typeof s.at === 'number' ? s.at : 0);
        if (typeof s.token !== 'string' || !(age <= TOKEN_MS)) {
          storage().removeItem(key);
          return undefined;
        }
        if (age > EMPTY_MS)
          return { token: s.token, approved: [], fails: 0, locked: false, rotations: [] };
        return {
          token: s.token,
          approved: strings(s.approved),
          fails: Number.isInteger(s.fails) ? (s.fails as number) : 0,
          locked: s.locked === true,
          rotations: Array.isArray(s.rotations)
            ? s.rotations.filter((x): x is number => Number.isFinite(x))
            : [],
        };
      } catch {
        return undefined;
      }
    },
    save(s) {
      try {
        storage().setItem(key, JSON.stringify({ ...s, at: now() }));
      } catch {
        /* blocked: the room just isn't remembered */
      }
    },
  };
}
