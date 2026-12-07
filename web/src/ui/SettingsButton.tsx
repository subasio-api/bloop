import { Suspense, lazy, useRef, useState } from 'react';
import { Settings as Gear } from 'lucide-react';

// The screen itself loads the first time someone opens it.
const Settings = lazy(() => import('./Settings.tsx').then((m) => ({ default: m.Settings })));

/** The gear: one screen with every setting. */
export function SettingsButton() {
  const [open, setOpen] = useState(false);
  const gear = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={gear}
        onClick={() => setOpen(true)}
        aria-label="Settings"
        aria-haspopup="dialog"
        title="Settings"
        data-testid="settings"
        className="btn btn-quiet !p-3"
      >
        <Gear size={20} />
      </button>
      {open && (
        <Suspense fallback={null}>
          <Settings onClose={() => setOpen(false)} returnFocus={() => gear.current?.focus()} />
        </Suspense>
      )}
    </>
  );
}
