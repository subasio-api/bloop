import { Check } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { useSlice } from './useSlice.ts';
import { buildCards, deviceName, effectiveExcluded, setSelected } from '../lib/people.ts';
import { useDevices } from './hooks.ts';
import { LaterChips } from './room/LaterChips.tsx';

const chip =
  'inline-flex min-h-11 items-center gap-1.5 rounded-full border px-3 text-sm font-bold outline-offset-2 transition-colors';

/**
 * "To: [Alex: MacBook, iPhone] [All]". One chip per person (tap to pick all their devices),
 * per-device chips for people with several, and an All chip. The choice is saved on this device.
 */
export function RecipientPicker() {
  const { groups, renames, excluded: saved } = useSlice('groups', 'renames', 'excluded');
  const open = useBloop((s) => s.status === 'open');
  const devices = useDevices();
  const cards = buildCards(devices, groups, renames);
  const keys = devices.map((d) => d.key);
  const excluded = effectiveExcluded(keys, saved);
  const on = (k: string) => !excluded.includes(k);
  const allOn = keys.length > 0 && keys.every(on);
  const lone = keys.length === 1;

  const oneOnOne = useBloop((s) => s.oneOnOne !== undefined);

  // Alone in a 1-on-1: the one person it is for, to leave files for.
  if (!cards.length && oneOnOne)
    return (
      <div data-testid="recipients" role="group" aria-label="Send to" className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-bold text-muted">To:</span>
        <LaterChips present={[]} />
      </div>
    );
  if (!cards.length) {
    return (
      <p data-testid="recipients" className="text-sm font-bold text-muted">
        {/* Tests and people read this exact line as "the room is open and empty", so only then. */}
        {open ? 'Waiting for someone to join' : 'Getting the room ready…'}
      </p>
    );
  }

  const pick = (which: string[], next: boolean) => patch({ excluded: setSelected(saved, which, next) });

  return (
    <div
      data-testid="recipients"
      role="group"
      aria-label="Send to"
      className="flex flex-wrap items-center gap-2"
    >
      <span className="text-sm font-bold text-muted">To:</span>
      {cards.map((c) => {
        const ks = c.devices.map((d) => d.key);
        const all = ks.every(on);
        const some = ks.some(on);
        return (
          <span
            key={c.id}
            data-testid="recipient"
            data-person={c.name}
            data-key={ks[0]}
            className="inline-flex flex-wrap items-center gap-1 rounded-full"
          >
            <button
              type="button"
              aria-pressed={all}
              aria-label={`${c.name}: ${all ? 'picked' : some ? 'partly picked' : 'not picked'}`}
              disabled={lone}
              onClick={() => pick(ks, !all)}
              className={`${chip} ${some ? 'border-violet bg-card text-text' : 'border-edge bg-bg2 text-muted'}`}
            >
              {some && <Check size={14} aria-hidden />}
              {c.name}
            </button>
            {c.devices.length > 1 &&
              c.devices.map((d) => (
                <button
                  key={d.key}
                  type="button"
                  data-testid="recipient-device"
                  aria-pressed={on(d.key)}
                  aria-label={`${deviceName(d, renames)}: ${on(d.key) ? 'picked' : 'not picked'}`}
                  onClick={() => pick([d.key], !on(d.key))}
                  className={`${chip} ${on(d.key) ? 'border-violet bg-card text-text' : 'border-edge bg-bg2 text-muted'}`}
                >
                  {on(d.key) && <Check size={14} aria-hidden />}
                  {deviceName(d, renames)}
                </button>
              ))}
          </span>
        );
      })}
      {!lone && (
        <button
          type="button"
          data-testid="recipient-all"
          aria-pressed={allOn}
          onClick={() => pick(keys, !allOn)}
          className={`${chip} ${allOn ? 'border-violet bg-card text-text' : 'border-edge bg-bg2 text-muted'}`}
        >
          {allOn && <Check size={14} aria-hidden />}
          All
        </button>
      )}
      <LaterChips present={keys} />
    </div>
  );
}
