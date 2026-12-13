import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Pencil, X } from 'lucide-react';
import { patch } from '../store.ts';
import { useSlice } from './useSlice.ts';
import { buildCards, personName, rename, tint } from '../lib/people.ts';
import { Orb } from './Orb.tsx';
import { useDevices } from './hooks.ts';
import { MergeMenu } from './people/menus.tsx';

/** Springs in when a device joins, with Rename and Merge right there. */
export function JoinToast() {
  const { joined, known, groups, renames } = useSlice('joined', 'known', 'groups', 'renames');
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
    // Over the chat column on desktop, so it never covers the send bar.
    <div className="pointer-events-none fixed inset-x-0 top-3 z-40 flex justify-center px-4 lg:bottom-24 lg:left-auto lg:top-auto lg:w-96 xl:max-2xl:w-80">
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
            className="pointer-events-auto flex w-full max-w-md items-center gap-3 rounded-xl border p-4 text-text"
            style={{
              borderColor: card.color,
              background: tint(card.color, 30),
              boxShadow: `var(--elev-lg), 0 5px 0 ${card.color}`,
            }}
          >
            <Orb color={card.color} kind={device.kind} size={52} active />
            <div className="min-w-0 flex-1">
              {editing ? (
                <input
                  autoFocus
                  defaultValue={card.name}
                  aria-label="Name for this device"
                  onKeyDown={(e) => {
                    if (e.key !== 'Enter') return;
                    const [g, r] = rename(
                      groups,
                      renames,
                      card,
                      e.currentTarget.value.trim().slice(0, 40) || card.name,
                    );
                    patch({ groups: g, renames: r });
                    dismiss();
                  }}
                  onBlur={() => setEditing(false)}
                  className="w-full rounded-lg border-2 border-edge bg-card px-2 py-1 font-display text-lg text-text outline-none"
                />
              ) : (
                <p className="line-clamp-2 break-words font-display text-lg">
                  {inGroup ? card.name : personName(device, renames)} joined
                </p>
              )}
              <div className="mt-1 flex gap-1 text-sm">
                <button onClick={() => setEditing(true)} className="btn-ghost !text-text">
                  <Pencil size={14} /> Rename
                </button>
                {!inGroup && cards.length > 1 && (
                  <MergeMenu card={card} cards={cards} onDone={dismiss} />
                )}
              </div>
            </div>
            <button
              onClick={dismiss}
              aria-label="Dismiss"
              className="btn-ghost self-start !p-1 !text-text"
            >
              <X size={18} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
