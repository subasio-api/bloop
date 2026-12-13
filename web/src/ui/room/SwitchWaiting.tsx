import { useEffect } from 'react';
import { formatCode } from '@bloop/shared';
import { codeOf } from '../../lib/roomRules.ts';
import { stay, switchNow, useRoomSwitch } from './roomSwitch.ts';

/** While a switch waits for files to finish: where it goes, and Switch now or Stay. */
export function SwitchWaiting() {
  const to = useRoomSwitch((s) => s.to);
  // Leaving this room some other way calls off a switch still waiting.
  useEffect(() => stay, []);
  if (!to) return null;
  return (
    <div
      role="status"
      data-testid="switch-waiting"
      className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-card p-3 text-sm text-text"
    >
      <span className="min-w-0 flex-1">
        Going to <span className="font-bold">{to.name || formatCode(codeOf(to))}</span> when the files moving
        here are done.
      </span>
      <button className="btn btn-quiet !py-1.5" data-testid="switch-now" onClick={switchNow}>
        Switch now (they stop)
      </button>
      <button className="btn btn-quiet !py-1.5" data-testid="switch-stay" onClick={stay}>
        Stay
      </button>
    </div>
  );
}
