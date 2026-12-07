import { useEffect } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Bell, X } from 'lucide-react';
import { patch, useBloop } from '../store.ts';

const SHOW_MS = 5000;
const dismiss = () => patch({ toast: undefined });

/** "Someone sent you something", inside the app. Names show here; lock screens stay discreet. */
export function BloopToast({ onOpen }: { onOpen: (tab: 'files' | 'chat') => void }) {
  const toast = useBloop((s) => s.toast);

  useEffect(() => {
    if (!toast) return;
    let timer: number | undefined;
    // The countdown only runs while someone can see it.
    const run = () => {
      window.clearTimeout(timer);
      if (document.visibilityState === 'visible') timer = window.setTimeout(dismiss, SHOW_MS);
    };
    run();
    addEventListener('visibilitychange', run);
    return () => {
      window.clearTimeout(timer);
      removeEventListener('visibilitychange', run);
    };
  }, [toast]);

  return (
    // Top of the screen on phones, over the chat heading on desktop: never over the send bar.
    <div className="pointer-events-none fixed inset-x-0 top-2 z-50 flex justify-center px-3 lg:left-auto lg:right-0 lg:w-96 xl:max-2xl:w-80">
      <AnimatePresence>
        {toast && (
          <motion.div
            initial={{ opacity: 0, y: -12 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -12 }}
            transition={{ duration: 0.2, ease: 'easeOut' }}
            role="status"
            data-testid="bloop-toast"
            className="pointer-events-auto flex w-full max-w-md items-center rounded-xl border border-violet bg-card text-text shadow-[var(--elev-lg)]"
          >
            <button
              onClick={() => {
                onOpen(toast.tab);
                dismiss();
              }}
              className="flex min-h-11 min-w-0 flex-1 items-center gap-3 rounded-xl px-3 py-2 text-left"
            >
              <Bell size={18} className="shrink-0 text-violet" aria-hidden />
              <span className="min-w-0 break-words text-sm font-bold">{toast.text}</span>
            </button>
            <button
              onClick={dismiss}
              aria-label="Close notification"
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
