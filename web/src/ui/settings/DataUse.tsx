import { patch, useBloop } from '../../store.ts';
import { Section, Toggle } from './parts.tsx';

/** Speed limits people can choose, in MiB a second (0 is no limit). */
export const CAPS = [0, 0.5, 1, 2, 5, 10, 25];

export const capLabel = (n: number) => (n === 0 ? 'No limit' : `${n} MB/s`);

/** The speed cap and "pause on metered connections". Saved on this device only. */
export function DataUse() {
  const cap = useBloop((s) => s.capMBps);
  const pause = useBloop((s) => s.pauseMetered);
  // A value saved by an older or newer version still shows up as itself.
  const options = CAPS.includes(cap) ? CAPS : [...CAPS, cap].sort((a, b) => a - b);
  return (
    <Section title="Data use">
      <label className="flex min-h-11 items-center gap-3 text-[13px] font-medium">
        <span className="flex-1">
          Sending speed limit
          <span className="block font-normal text-muted">
            The most all your sending uses at once. Receiving is not limited.
          </span>
        </span>
        <select
          aria-label="Sending speed limit"
          className="rounded-lg border border-edge bg-transparent p-2"
          value={cap}
          onChange={(e) => patch({ capMBps: Number(e.target.value) })}
        >
          {options.map((n) => (
            <option key={n} value={n}>
              {capLabel(n)}
            </option>
          ))}
        </select>
      </label>
      <Toggle
        label="Pause sending on mobile data"
        about="Holds files back while this device is on mobile data or has data saver on, until you choose Send anyway. Only browsers that report this can tell."
        checked={pause}
        onChange={(on) => patch({ pauseMetered: on })}
      />
    </Section>
  );
}
