import { useEffect, useState } from 'react';
import { Timer } from 'lucide-react';
import { pauseLeft } from '../../room/spokenPause.ts';
import { patch, useBloop } from '../../store.ts';

/**
 * Host: while joining by the spoken words is paused, how long is left. It ticks once a second, and
 * only while the page can be seen; when the time is up it goes away.
 */
export function SpokenPause() {
  const until = useBloop((s) => s.spokenPausedUntil);
  const [now, setNow] = useState(Date.now);

  useEffect(() => {
    if (until === undefined) return;
    let timer: number | undefined;
    const run = () => {
      window.clearInterval(timer);
      setNow(Date.now());
      if (document.visibilityState === 'visible') timer = window.setInterval(() => setNow(Date.now()), 1000);
    };
    run();
    document.addEventListener('visibilitychange', run);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', run);
    };
  }, [until]);

  const left = pauseLeft(until, now);
  // Over: the words work again, so nothing is left to show.
  useEffect(() => {
    if (until !== undefined && left === undefined && until <= Date.now()) patch({ spokenPausedUntil: undefined });
  }, [until, left]);
  if (!left) return null;
  return (
    <p
      role="status"
      data-testid="spoken-pause"
      className="surface flex items-center gap-2 border border-sunny p-4 font-bold"
    >
      <Timer size={18} aria-hidden /> Joining by the spoken words opens again in {left}. Links and QR codes still work.
    </p>
  );
}
