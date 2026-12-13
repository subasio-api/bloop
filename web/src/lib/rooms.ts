import { createStore, del, get, set, values } from 'idb-keyval';
import type { RoomCode } from '@bloop/shared';
import { cleanName, ordered, overflow, visited, type SavedRoom } from './roomRules.ts';

/** The saved rooms on this device (rules in `roomRules.ts`). */
export * from './roomRules.ts';

// Its own database, so saved rooms never mix with contacts or a room's state.
let store: ReturnType<typeof createStore> | undefined;
const db = () => (store ??= createStore('bloop-rooms', 'rooms'));

const listeners = new Set<() => void>();
/** Called after any saved room changes. Returns the unsubscribe. */
export function onRoomsChange(f: () => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}
const changed = () => listeners.forEach((f) => f());

export const listRooms = async (): Promise<SavedRoom[]> => ordered(await values<SavedRoom>(db()));

/** Notes that this device is in `code` now (a room with its secret); keeps the list at MAX_ROOMS. */
export async function rememberRoom(code: RoomCode, now = Date.now()): Promise<void> {
  const next = visited(await get<SavedRoom>(code.nameplate, db()), code, now);
  if (!next) return;
  await set(next.roomId, next, db());
  for (const id of overflow(await values<SavedRoom>(db()))) await del(id, db());
  changed();
}

async function change(roomId: string, f: (r: SavedRoom) => SavedRoom) {
  const r = await get<SavedRoom>(roomId, db());
  if (!r) return;
  await set(roomId, f(r), db());
  changed();
}

export const renameRoom = (roomId: string, name: string) => change(roomId, (r) => ({ ...r, name: cleanName(name) }));

export const pinRoom = (roomId: string, on: boolean, now = Date.now()) =>
  change(roomId, ({ pinnedAt: _, ...r }) => (on ? { ...r, pinnedAt: now } : r));

export const forgetRoom = (roomId: string) => del(roomId, db()).then(changed);
