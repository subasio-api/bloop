import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { RefreshCw, X } from 'lucide-react';
import { useBloop } from '../store.ts';
import { applyUpdate, isBusy, useUpdate } from '../lib/updates.ts';
import { current } from './hooks.ts';

const busyNow = () => isBusy(useBloop.getState(), current.mesh?.transferring());

/** True while a transfer or game is under way. Checked each second, only while an update waits. */
function useBusy(watch: boolean) {
  const [busy, setBusy] = useState(busyNow);
  useEffect(() => {
    if (!watch) return;
    const check = () => setBusy(busyNow());
    check();
    const timer = window.setInterval(check, 1000);
    const off = useBloop.subscribe(check);
    return () => {
      window.clearInterval(timer);
      off();
    };
  }, [watch]);
  return busy;
}

/** Reloading empties the Files list, so say so while it holds received files. */
function SaveFirst() {
  const files = useBloop((s) => s.inbox.some((i) => i.file?.status === 'done'));
  return files ? (
    <span className="block text-[13px] font-normal text-muted">
      Save your received files first: updating clears the list.
    </span>
  ) : null;
}

/** The desktop installer can fail (the web update can't: it only reloads). */
function Failed() {
  const failed = useUpdate((s) => s.failed);
  return failed ? (
    <span role="alert" className="block text-[13px] font-normal">
      The update didn’t install. Try again, or restart bloop later.
    </span>
  ) : null;
}

/** "A new version is ready". Stays out of the way until nothing is being sent or played. */
export function UpdateToast() {
  const { ready, later } = useUpdate();
  const busy = useBusy(ready);
  return (
    <div className="pointer-events-none fixed inset-x-0 top-2 z-40 flex justify-center px-3">
      <AnimatePresence>
        {ready && !later && !busy && (
          <motion.div
            initial={{ opacity: 0, y: -12 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -12 }}
            transition={{ duration: 0.2, ease: 'easeOut' }}
            role="status"
            data-testid="update-toast"
            className="pointer-events-auto flex w-full max-w-md items-center gap-2 rounded-xl border border-violet bg-card py-2 pl-3 pr-1 text-text shadow-[var(--elev-lg)]"
          >
            <p className="min-w-0 flex-1 text-sm font-bold">
              A new version of bloop is ready.
              <SaveFirst />
              <Failed />
            </p>
            <button className="btn tone-violet" onClick={() => applyUpdate(busyNow())}>
              Update
            </button>
            <button
              onClick={() => useUpdate.setState({ later: true })}
              aria-label="Update later"
              className="btn-ghost min-h-11 min-w-11 justify-center !text-text"
            >
              <X size={18} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** The same Update, in Settings > About, for anyone who closed the popup. */
export function UpdateRow() {
  const ready = useUpdate((s) => s.ready);
  const busy = useBusy(ready);
  if (!ready) return null;
  return (
    <div className="flex flex-col gap-2 text-[13px] font-medium">
      <p>
        A new version of bloop is ready.
        {busy && (
          <span className="block font-normal text-muted">
            You can update when your transfer or game is finished.
          </span>
        )}
        <SaveFirst />
        <Failed />
      </p>
      <button
        className="btn tone-violet self-start"
        disabled={busy}
        onClick={() => applyUpdate(busyNow())}
      >
        <RefreshCw size={16} /> Update
      </button>
    </div>
  );
}
