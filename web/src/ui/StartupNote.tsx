import { useEffect, useState } from 'react';
import { autostartApi } from '../platform/autostart.ts';

/** First run of the desktop app: says that bloop starts at login (on by default) and why. Shown once. */
export function StartupNote() {
  const [api] = useState(() => autostartApi());
  const [show, setShow] = useState(false);
  useEffect(() => {
    api?.status().then((s) => setShow(s.explain), () => {});
  }, [api]);
  if (!api || !show) return null;
  const done = (turnOff: boolean) => {
    setShow(false);
    void (turnOff ? api.set(false) : Promise.resolve()).finally(() => api.explained());
  };
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-3 z-40 flex justify-center px-3">
      <div
        role="status"
        data-testid="startup-note"
        className="pointer-events-auto flex w-full max-w-md flex-col gap-2 rounded-xl border border-violet bg-card p-3 text-text shadow-[var(--elev-lg)]"
      >
        <p className="text-sm font-bold">
          bloop starts when you sign in
          <span className="block text-[13px] font-normal text-muted">
            It waits in the tray, so people you know can send you things while the window is closed.
            You can change this in Settings.
          </span>
        </p>
        <div className="flex gap-2">
          <button className="btn tone-violet" onClick={() => done(false)}>
            Got it
          </button>
          <button className="btn btn-quiet" onClick={() => done(true)}>
            Don’t start at login
          </button>
        </div>
      </div>
    </div>
  );
}
