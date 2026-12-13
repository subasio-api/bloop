import { motion } from 'motion/react';
import { Files } from 'lucide-react';
import { memo, useState, type ReactNode } from 'react';
import { patch, useBloop, type InboxItem } from '../store.ts';
import { tint } from '../lib/people.ts';
import { formatSize } from './bits.tsx';
import { current, useDevices, usePersonOf } from './hooks.ts';

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/**
 * A Drop bundle (several files sent together) as one card: who, how many and how big, one answer for
 * all of them while they are asked about (Accept all, Decline, Always accept from <name>), then their
 * progress. Each file's own row (its own answer, save, pause, cancel) is inside, and can be folded away.
 */
export const DropCard = memo(function DropCard({
  items,
  count,
  children,
}: {
  items: InboxItem[];
  count: number;
  children: ReactNode;
}) {
  const { from } = items[0];
  const bundle = items[0].file!.bundle!.id;
  const person = usePersonOf()(from);
  const device = useDevices().find((d) => d.key === from);
  const keyChanged = useBloop((s) => !!s.keyChanged[from]);
  // Open at first, so each file can still be answered on its own; Hide files folds a long drop away.
  const [open, setOpen] = useState(true);
  const files = items.map((i) => i.file!);
  const size = files.reduce((n, f) => n + f.size, 0);
  const received = files.reduce((n, f) => n + (f.status === 'done' ? f.size : f.received), 0);
  const offered = files.filter((f) => f.status === 'offered').length;
  const done = files.filter((f) => f.status === 'done').length;
  const bad = files.filter((f) => f.status === 'bad').length;
  const answer = (accept: boolean) => current.mesh?.receiver.answerBundle(from, bundle, accept);
  const always = () => {
    if (!device) return;
    answer(true);
    void import('../room/alwaysAccept.ts')
      .then(({ alwaysAcceptFrom }) => alwaysAcceptFrom(device, { name: person.name, color: person.color }))
      .catch(() => patch({ warning: `Couldn’t save “Always accept from ${person.name}” on this device. Try again.` }));
  };
  return (
    <motion.div
      initial={{ opacity: 0, y: 16, scale: 0.96 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.9 }}
      data-testid="drop-card"
      className="flex flex-col gap-3 rounded-xl border p-4 text-text"
      style={{ borderColor: person.color, background: tint(person.color, 22), boxShadow: `0 4px 0 ${person.color}` }}
    >
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <Files size={18} aria-hidden />
            <span className="font-medium">
              <span className="font-extrabold">{person.name}</span> sent {plural(count, 'file')}
            </span>
            <span className="text-sm text-muted" data-testid="drop-size">
              {formatSize(size)}
              {items.length < count ? ` so far (${items.length} here)` : ''}
            </span>
          </div>
          <p className="mt-1 text-xs font-bold text-muted" role="status" data-testid="drop-progress">
            {offered
              ? `${person.name} wants to send you ${plural(offered, 'file')}`
              : `${done} of ${count} arrived${bad ? ` · ${bad} didn’t arrive` : ''}`}
          </p>
          {!offered && done + bad < items.length && (
            <div
              className="mt-2 h-3 overflow-hidden rounded-full border-2 border-edge bg-card"
              role="progressbar"
              aria-valuenow={Math.round((received / Math.max(1, size)) * 100)}
            >
              <div
                className="h-full rounded-full transition-[width]"
                style={{ width: `${(received / Math.max(1, size)) * 100}%`, background: person.color }}
              />
            </div>
          )}
        </div>
        {offered > 0 && (
          <div className="flex flex-wrap gap-2">
            <button data-testid="drop-accept" onClick={() => answer(true)} className="btn tone-lime min-h-11 !py-1.5">
              Accept all
            </button>
            <button data-testid="drop-decline" onClick={() => answer(false)} className="btn-ghost min-h-11 !py-1.5">
              Decline
            </button>
            {device && !keyChanged && (
              <button data-testid="drop-always" onClick={always} className="btn-ghost min-h-11 !py-1.5">
                Always accept from {person.name}
              </button>
            )}
          </div>
        )}
      </div>
      <button
        className="btn-ghost self-start !py-1 text-sm"
        aria-expanded={open}
        data-testid="drop-toggle"
        onClick={() => setOpen((o) => !o)}
      >
        {open ? 'Hide files' : `Show the ${plural(items.length, 'file')}`}
      </button>
      {open && <div className="flex flex-col gap-2">{children}</div>}
    </motion.div>
  );
});
