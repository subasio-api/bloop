import { AnimatePresence, motion } from 'motion/react';
import { AlertTriangle, RotateCcw } from 'lucide-react';
import { useBloop } from '../store.ts';
import { failureText } from '../lib/transferErrors.ts';

/** Every failed send, receive or save, in plain words, each with a Retry. Never fails silently. */
export function TransferErrors() {
  const errors = useBloop((s) => s.transferErrors);
  if (!errors.length) return null;
  return (
    <section aria-label="Problems" className="flex flex-col gap-2">
      <AnimatePresence initial={false}>
        {errors.map((e) => (
          <motion.div
            key={`${e.dir}:${e.id}`}
            layout
            initial={{ opacity: 0, y: -8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            role="alert"
            data-testid="transfer-error"
            className="surface flex flex-wrap items-center gap-3 border-[3px] border-coral p-3 font-bold"
          >
            <AlertTriangle size={20} className="shrink-0" aria-hidden />
            <span className="min-w-0 flex-1 break-words">
              {failureText(e.dir, e.name, e.reason)}
            </span>
            <button onClick={e.retry} className="btn tone-violet !py-1.5">
              <RotateCcw size={16} /> Retry
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </section>
  );
}
