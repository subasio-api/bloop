import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { Layers } from 'lucide-react';
import { RoomList, useSavedRooms } from '../RoomList.tsx';
import { switchRoom } from './roomSwitch.ts';

/**
 * The Rooms button in a room (loaded after the room shows): the saved rooms, to switch to one
 * without dropping files on the way. Shown once there is another room to go to.
 */
export default function RoomsDialog({ current, labelClass }: { current: string; labelClass: string }) {
  const list = useSavedRooms();
  const [open, setOpen] = useState(false);
  if (!list || list.length < 2) return null;
  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger asChild>
        <button className="btn btn-quiet" title="Your rooms" data-testid="rooms-button">
          <Layers size={18} /> <span className={labelClass}>Rooms</span>
        </button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[85dvh] w-[min(92vw,30rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]">
          <Dialog.Title className="font-display text-2xl">Your rooms</Dialog.Title>
          <Dialog.Description className="mb-3 mt-1 text-sm text-muted">
            Kept on this device only. Files still moving here finish before you switch.
          </Dialog.Description>
          <RoomList
            list={list}
            current={current}
            open={(r) => {
              setOpen(false);
              switchRoom(r);
            }}
          />
          <Dialog.Close className="btn btn-quiet mt-4">Close</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
