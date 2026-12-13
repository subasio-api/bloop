import { useEffect, useState } from 'react';
import { Check, DoorOpen, Pencil, Pin, PinOff, Trash2 } from 'lucide-react';
import { formatCode } from '@bloop/shared';
import { MAX_NAME, codeOf, type SavedRoom } from '../lib/roomRules.ts';
import { patch } from '../store.ts';

/** The rooms saved on this device, kept up to date. */
export function useSavedRooms(): SavedRoom[] | undefined {
  const [rooms, setRooms] = useState<SavedRoom[]>();
  useEffect(() => {
    let live = true;
    let off = () => {};
    void import('../lib/rooms.ts')
      .then((r) => {
        const load = () => void r.listRooms().then((l) => live && setRooms(l), () => live && setRooms([]));
        load();
        off = r.onRoomsChange(load);
      })
      .catch(() => live && setRooms([]));
    return () => {
      live = false;
      off();
    };
  }, []);
  return rooms;
}

const failed = (what: string) => () => patch({ warning: `Couldn’t ${what} on this device. Try again.` });
const rooms = () => import('../lib/rooms.ts');

/**
 * Rooms: the ones this device was in, to go back to, rename, pin or forget. `current` is the room
 * being shown (it can't be opened again); `open` goes to a room.
 */
export function RoomList({
  list,
  current,
  open,
}: {
  list: SavedRoom[];
  current?: string;
  open: (r: SavedRoom) => void;
}) {
  return (
    <ul className="flex w-full flex-col gap-2" data-testid="room-list">
      {list.map((r) => (
        <RoomRow key={r.roomId} room={r} here={r.roomId === current} open={() => open(r)} />
      ))}
    </ul>
  );
}

function RoomRow({ room, here, open }: { room: SavedRoom; here: boolean; open: () => void }) {
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(room.name);
  const code = formatCode(codeOf(room));
  const pinned = room.pinnedAt !== undefined;
  const save = () => {
    setEditing(false);
    void rooms()
      .then((r) => r.renameRoom(room.roomId, name))
      .catch(failed('rename the room'));
  };
  return (
    <li
      data-testid="saved-room"
      className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-card p-2 pl-3 text-text"
    >
      {editing ? (
        <form
          className="flex min-w-0 flex-1 gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <input
            autoFocus
            value={name}
            maxLength={MAX_NAME}
            onChange={(e) => setName(e.target.value)}
            aria-label={`Name for room ${code}`}
            data-testid="room-name-input"
            className="min-h-11 min-w-0 flex-1 rounded-xl border border-edge bg-card px-3 text-base text-text"
          />
          <button type="submit" className="btn btn-quiet !p-2" aria-label="Save name">
            <Check size={16} />
          </button>
        </form>
      ) : (
        <div className="min-w-0 flex-1">
          <div className="truncate font-bold" data-testid="saved-room-name">
            {room.name || code}
          </div>
          <div className="text-xs text-muted">
            {room.name ? code : 'Room'}
            {here ? ' · you are here' : ''}
            {pinned ? ' · pinned' : ''}
          </div>
        </div>
      )}
      {!editing && (
        <>
          <button
            className="btn btn-quiet !p-2"
            aria-label={`Rename ${room.name || code}`}
            title="Rename"
            onClick={() => {
              setName(room.name);
              setEditing(true);
            }}
          >
            <Pencil size={16} />
          </button>
          <button
            className="btn btn-quiet !p-2"
            aria-label={pinned ? `Unpin ${room.name || code}` : `Pin ${room.name || code}`}
            aria-pressed={pinned}
            title={pinned ? 'Unpin' : 'Pin to the top'}
            onClick={() => void rooms().then((r) => r.pinRoom(room.roomId, !pinned)).catch(failed('pin the room'))}
          >
            {pinned ? <PinOff size={16} /> : <Pin size={16} />}
          </button>
          <button
            className="btn btn-quiet !p-2"
            aria-label={`Forget ${room.name || code}`}
            title="Forget this room on this device"
            onClick={() => void rooms().then((r) => r.forgetRoom(room.roomId)).catch(failed('forget the room'))}
          >
            <Trash2 size={16} />
          </button>
          {!here && (
            <button className="btn tone-violet !py-1.5" data-testid="open-room" onClick={open}>
              <DoorOpen size={16} /> Open
            </button>
          )}
        </>
      )}
    </li>
  );
}
