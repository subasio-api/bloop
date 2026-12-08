import { useEffect, useState } from 'react';
import { useBloop } from '../../store.ts';

const HINT_KEY = 'bloop-hint-seen';
const seenHint = () => {
  try {
    return localStorage.getItem(HINT_KEY) === '1';
  } catch {
    return true;
  }
};

/** Three short steps, shown on the very first visit only. */
export function FirstVisitHint() {
  const [show, setShow] = useState(() => !seenHint());
  const sent = useBloop((s) => s.sentOnce);
  useEffect(() => {
    // Seen as soon as it appears, so it never comes back after a reload.
    if (show)
      try {
        localStorage.setItem(HINT_KEY, '1');
      } catch {
        /* blocked: it just won't be remembered */
      }
  }, [show]);
  if (!show || sent) return null;
  const steps = ['Share the code', 'Tap someone to pick them', 'Drop a file or type to send'];
  return (
    <aside
      aria-label="How it works"
      data-testid="first-hint"
      className="surface flex flex-wrap items-center gap-x-5 gap-y-2 border-2 border-dashed border-violet px-3 py-1 text-sm font-bold"
    >
      <ol className="flex flex-1 flex-wrap gap-x-5 gap-y-1">
        {steps.map((s, i) => (
          <li key={s} className="flex items-center gap-2">
            <span className="grid h-6 w-6 place-items-center rounded-full bg-violet text-xs text-on-violet">
              {i + 1}
            </span>
            {s}
          </li>
        ))}
      </ol>
      <button onClick={() => setShow(false)} className="btn btn-quiet !py-1">
        Got it
      </button>
    </aside>
  );
}
