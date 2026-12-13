import { useEffect, useState } from 'react';
import { autostartApi } from '../../platform/autostart.ts';
import { SaveLocation } from './SaveLocation.tsx';
import { Section, Toggle } from './parts.tsx';

/** "Launch at login", in the desktop app only. The system keeps the answer. */
export function Startup() {
  const [api] = useState(() => autostartApi());
  const [on, setOn] = useState<boolean>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    api?.status().then((s) => setOn(s.enabled), () => setOn(undefined));
  }, [api]);
  if (!api) return null;
  return (
    <Section title="Desktop app">
      <Toggle
        label="Launch at login"
        about="bloop waits in the tray so people can reach you. Closing the window keeps it there."
        checked={on === true}
        disabled={on === undefined}
        onChange={(next) => {
          setFailed(false);
          api.set(next).then(
            () => setOn(next),
            () => setFailed(true),
          );
        }}
      />
      {failed && (
        <p role="alert" className="text-[13px] text-muted">
          Your system didn’t allow that change.
        </p>
      )}
      <SaveLocation />
    </Section>
  );
}
