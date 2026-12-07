import { useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { AlertTriangle, RotateCcw } from 'lucide-react';
import { useBloop } from '../store.ts';
import { failureText } from '../lib/transferErrors.ts';
import { debugText } from '../lib/debugInfo.ts';
import { CopyButton } from './CopyButton.tsx';

const MAX_VISIBLE = 3;

/** Every failed send, receive or save, in plain words, each with a Retry. Never fails silently. */
export function TransferErrors() {
  const all = useBloop((s) => s.transferErrors);
  const [showAll, setShowAll] = useState(false);
  if (!all.length) return null;
  // At most 3 are visible; the rest are grouped behind one button.
  const errors = showAll ? all : all.slice(0, MAX_VISIBLE);
  const hidden = all.length - errors.length;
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
            className="surface flex flex-wrap items-center gap-3 border border-coral p-3 font-bold"
          >
            <AlertTriangle size={20} className="shrink-0" aria-hidden />
            <span className="min-w-0 flex-1 break-words">
              {failureText(e.dir, e.name, e.reason)}
            </span>
            <button onClick={e.retry} className="btn tone-violet !py-1.5">
              <RotateCcw size={16} /> Retry
            </button>
            {e.detail && (
              <details data-testid="error-details" className="w-full text-sm font-normal">
                <summary className="cursor-pointer font-bold">Details</summary>
                <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 break-all">
                  <dt>Step</dt>
                  <dd data-testid="error-step">{e.detail.step}</dd>
                  <dt>Error</dt>
                  <dd data-testid="error-raw">
                    {e.detail.errorName}: {e.detail.errorMessage}
                  </dd>
                </dl>
                <CopyButton text={debugText(e.detail)} label="Copy debug info" className="mt-2" />
              </details>
            )}
          </motion.div>
        ))}
      </AnimatePresence>
      {(hidden > 0 || (showAll && all.length > MAX_VISIBLE)) && (
        <button
          data-testid="errors-more"
          onClick={() => setShowAll((v) => !v)}
          className="btn-ghost min-h-11 self-start !py-1.5"
        >
          {showAll ? 'Show fewer problems' : `Show ${hidden} more problem${hidden === 1 ? '' : 's'}`}
        </button>
      )}
    </section>
  );
}
