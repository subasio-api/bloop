import { motion } from 'motion/react';
import { useBloop, type PeerView } from '../../store.ts';
import { useNow } from '../bits.tsx';
import { CopyButton } from '../CopyButton.tsx';
import { current } from '../hooks.ts';
import { Orb } from '../Orb.tsx';

/** A device that is still connecting, or not answering. */
export function PendingChip({ peer }: { peer: PeerView }) {
  const now = useNow(2000);
  const directOnly = useBloop((s) => s.directOnly);
  const stuck = peer.stalled || now - peer.since > 20_000;
  return (
    <motion.div
      layout
      initial={{ opacity: 0, scale: 0.6 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.6 }}
      className="flex w-full items-center gap-3 rounded-xl border border-dashed border-violet bg-card p-3 text-text sm:w-80"
    >
      <motion.div
        animate={{ scale: [1, 1.12, 1] }}
        transition={{ duration: 1.6, repeat: Infinity }}
        className="shrink-0"
      >
        <Orb color="var(--c-violet)" size={44} />
      </motion.div>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-bold text-muted">
          {stuck
            ? directOnly
              ? 'No direct path to this device yet, and “Direct only” is on. Try again, or turn it off in Settings.'
              : 'This device isn’t answering. Check that bloop is still open on it, then try again.'
            : peer.state === 'verifying'
              ? 'Checking the room code…'
              : 'Connecting…'}
        </p>
        {stuck && (
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => current.mesh?.retryPeer(peer.id)}
              className="min-h-11 rounded-xl border-2 border-violet px-4 text-sm font-bold text-text"
            >
              Retry
            </button>
            <CopyButton text={() => current.mesh?.report() ?? ''} label="Copy debug info" />
          </div>
        )}
      </div>
    </motion.div>
  );
}
