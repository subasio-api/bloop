import { Clock } from 'lucide-react';
import { patch, useBloop } from '../../store.ts';
import { useSavedPeople } from '../people/useSaved.ts';

const chip =
  'inline-flex min-h-11 items-center gap-1.5 rounded-full border px-3 text-sm font-bold outline-offset-2 transition-colors';

/**
 * Saved people who aren't in the room: tap one to leave files for them. The files wait on this device
 * and go as soon as that person's device joins the room.
 */
export function LaterChips({ present }: { present: string[] }) {
  const later = useBloop((s) => s.later);
  const only = useBloop((s) => s.oneOnOne);
  // A 1-on-1 is for one person: nobody else is offered.
  const away = (useSavedPeople() ?? []).filter(
    (c) => !present.includes(c.key) && (only === undefined || c.key === only),
  );
  if (!away.length) return null;
  const toggle = (key: string) =>
    patch({ later: later.includes(key) ? later.filter((k) => k !== key) : [...later, key] });
  return (
    <>
      {away.map((c) => {
        const on = later.includes(c.key);
        return (
          <button
            key={c.key}
            type="button"
            data-testid="recipient-later"
            data-person={c.name}
            aria-pressed={on}
            aria-label={`${c.name}, not here: ${on ? 'files will wait for them' : 'tap to leave files for them'}`}
            onClick={() => toggle(c.key)}
            className={`${chip} ${on ? 'border-violet bg-card text-text' : 'border-edge border-dashed bg-bg2 text-muted'}`}
          >
            <Clock size={14} aria-hidden />
            {c.name}
          </button>
        );
      })}
    </>
  );
}
