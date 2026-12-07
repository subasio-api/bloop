import { useEffect, useState } from 'react';
import { CopyButton } from './CopyButton.tsx';
import { current } from './hooks.ts';

/** How long the server may stay silent before we call it unreachable. */
const PATIENCE_MS = 8000;

/** Shown while the signaling server isn't answering: the only time bloop says it can't connect. */
export function ServerStatus() {
  const [unreachable, setUnreachable] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setUnreachable(true), PATIENCE_MS);
    return () => clearTimeout(t);
  }, []);
  if (!unreachable)
    return (
      <p role="status" className="surface border-2 border-dashed border-line p-4 font-bold text-muted">
        Connecting to the room…
      </p>
    );
  return (
    <div role="alert" data-testid="server-unreachable" className="surface border border-coral p-4">
      <p className="font-bold">
        Can’t reach the bloop server. Check your internet, or try a phone hotspot.
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        <button className="btn tone-violet" onClick={() => current.mesh?.reconnect()}>
          Retry
        </button>
        <CopyButton text={() => current.mesh?.report() ?? ''} label="Copy debug info" />
      </div>
    </div>
  );
}
