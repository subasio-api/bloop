import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Pencil, X } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { buildCards, colorFor, deviceName, rename } from '../lib/people.ts';
import { KindIcon } from './bits.tsx';
import { useDevices } from './hooks.ts';
import { MergeMenu } from './People.tsx';

/** Springs in when a device joins, with Rename and Merge right there. */
export function JoinToast() {
  const { joined, known, groups, renames } = useBloop();
  const devices = useDevices();
  const key = joined.at(-1);
  const device = key ? known[key] : undefined;
  const [editing, setEditing] = useState(false);
  const [hover, setHover] = useState(false);
  const dismiss = () => {
    setEditing(false);
    patch((s) => ({ joined: s.joined.filter((k) => k !== key) }));
  };

  useEffect(() => {
    if (!key || editing || hover) return;
    const t = setTimeout(dismiss, 8000);
    return () => clearTimeout(t);
  });

  const cards = buildCards(devices, groups, renames);
  const card = cards.find((c) => c.devices.some((d) => d.key === key));
  const inGroup = Boolean(card?.group);

  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-20 z-40 flex justify-center px-4 lg:bottom-6 lg:right-96">
      <AnimatePresence>
        {device && card && (
          <motion.div
            key={key}
            initial={{ opacity: 0, y: 40, scale: 0.8 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 30, scale: 0.9 }}
            transition={{ type: 'spring', stiffness: 420, damping: 24 }}
            onMouseEnter={() => setHover(true)}
            onMouseLeave={() => setHover(false)}
            role="status"
            className="pointer-events-auto flex w-full max-w-md items-center gap-3 rounded-3xl border-2 bg-panel p-4 shadow-2xl"
            style={{ borderColor: colorFor(device.key) }}
          >
            <div className="grid size-12 shrink-0 place-items-center rounded-full" style={{ background: `${colorFor(device.key)}22`, color: colorFor(device.key) }}>
              <KindIcon kind={device.kind} />
            </div>
            <div className="min-w-0 flex-1">
              {editing ? (
                <input
                  autoFocus
                  defaultValue={card.name}
                  aria-label="Name for this device"
                  onKeyDown={(e) => {
                    if (e.key !== 'Enter') return;
                    const [g, r] = rename(groups, renames, card, e.currentTarget.value.trim().slice(0, 40) || card.name);
                    patch({ groups: g, renames: r });
                    dismiss();
                  }}
                  onBlur={() => setEditing(false)}
                  className="w-full rounded-lg bg-ink px-2 py-1 font-display text-lg font-bold outline-none"
                />
              ) : (
                <p className="truncate font-display text-lg font-bold">{inGroup ? card.name : deviceName(device, renames)} joined</p>
              )}
              <div className="mt-1 flex gap-1 text-sm">
                <button onClick={() => setEditing(true)} className="flex items-center gap-1 rounded-lg px-2 py-1 text-muted hover:bg-ink hover:text-white"><Pencil size={14} /> Rename</button>
                {!inGroup && cards.length > 1 && <MergeMenu card={card} cards={cards} onDone={dismiss} />}
              </div>
            </div>
            <button onClick={dismiss} aria-label="Dismiss" className="self-start rounded-lg p-1 text-muted hover:text-white"><X size={18} /></button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
