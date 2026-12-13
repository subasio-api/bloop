import { AnimatePresence, motion } from 'motion/react';
import { Smartphone } from 'lucide-react';
import { newCode } from '@bloop/shared';
import { deviceKind, isIOS } from '../../platform/device.ts';
import { patch, type RoomError } from '../../store.ts';
import { useSlice } from '../useSlice.ts';
import { go, roomPath } from '../nav.ts';
import { ServerStatus } from '../ServerStatus.tsx';
import { SpokenPause } from './SpokenPause.tsx';

const ERRORS: Record<RoomError, string> = {
  'no-room': 'There’s no room with that code. Check the number, or ask for a new code.',
  taken: 'That room is busy. Making a new one…',
  'room-locked': 'This room is locked. Ask the person who made it to unlock it.',
  paused:
    'Someone kept guessing this room’s code, so joining by its words is paused for a few minutes. Ask for a link or QR code.',
  full: 'This room is full (10 devices).',
  kicked: 'That code doesn’t match this room.',
  'wrong-code': 'That code doesn’t match this room. Check the two words.',
  idle: 'This room closed after 30 minutes with no activity.',
  denied: 'The person who made this room didn’t let you in.',
  'rate-limited': 'Too many tries from this network. Wait a minute, then try again.',
  offline: 'You’re offline. Joining a room needs the internet.',
  tampered: 'Bloop couldn’t confirm one device is safe, so it didn’t connect to it.',
  unsupported:
    'This browser can’t connect devices directly. Try a current Chrome, Edge, Firefox or Safari.',
};

/** What went wrong or needs attention, above the room. */
export function Alerts() {
  const { status, error, warning, sending, inbox } = useSlice('status', 'error', 'warning', 'sending', 'inbox');
  const busy = Object.keys(sending).length > 0 || inbox.some((i) => i.file?.status === 'receiving');
  return (
    <AnimatePresence>
      {status === 'error' && error && (
        <motion.div
          initial={{ opacity: 0, y: -8 }}
          animate={{ opacity: 1, y: 0 }}
          role="alert"
          className="surface border border-coral p-5"
        >
          <p className="text-lg font-bold">{ERRORS[error]}</p>
          <div className="mt-3 flex gap-3">
            <button
              onClick={() => go(roomPath(newCode()), { create: true })}
              className="btn tone-violet"
            >
              Create a room
            </button>
            <button onClick={() => go('/join')} className="btn btn-quiet">
              Join another
            </button>
          </div>
        </motion.div>
      )}
      {status !== 'error' && error === 'tampered' && (
        <p role="alert" className="surface border border-coral p-4 font-bold">
          {ERRORS.tampered}
        </p>
      )}
      {warning && (
        <motion.p
          initial={{ opacity: 0, y: -8 }}
          animate={{ opacity: 1, y: 0 }}
          role="alert"
          data-testid="warning"
          className="surface border border-coral p-4 font-bold"
        >
          {warning}
          <button className="btn btn-quiet ml-3 !py-1" onClick={() => patch({ warning: undefined })}>
            Dismiss
          </button>
        </motion.p>
      )}
      <SpokenPause key="spoken-pause" />
      {status === 'connecting' && <ServerStatus />}
      {busy && isIOS(deviceKind()) && (
        <p className="flex items-center gap-2 rounded-xl bg-lime p-4 font-bold text-on-lime">
          <Smartphone size={18} /> Keep Bloop open on screen until the transfer finishes.
        </p>
      )}
    </AnimatePresence>
  );
}
