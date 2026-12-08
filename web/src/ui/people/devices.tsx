import { useDraggable } from '@dnd-kit/core';
import { motion } from 'motion/react';
import { Split } from 'lucide-react';
import { deviceName, type Card, type Device } from '../../lib/people.ts';
import type { Geo, Placed } from '../../lib/scene.ts';
import { Orb } from '../Orb.tsx';
import { DeskItem } from '../RoomParts.tsx';
import { DEVICE_PREFIX } from './ids.ts';

/** One device on a desk: tap to pick it, drag it onto another desk to merge or onto the floor to split. */
export function DeskDevice({
  device,
  label,
  on,
  light,
  onToggle,
}: {
  device: Device;
  label: string;
  on: boolean;
  light: 'direct' | 'relay' | 'none';
  onToggle: () => void;
}) {
  const drag = useDraggable({ id: DEVICE_PREFIX + device.key });
  return (
    <button
      ref={(n) => drag.setNodeRef(n)}
      {...drag.listeners}
      {...drag.attributes}
      data-testid="desk-device"
      aria-pressed={on}
      aria-label={`Device ${label}: ${on ? 'picked' : 'not picked'}. Press to ${on ? 'unpick' : 'pick'}, or drag to another desk to merge`}
      title={label}
      onClick={onToggle}
      className="grid min-h-9 min-w-9 cursor-grab touch-none place-items-center rounded-md active:cursor-grabbing"
      style={{
        opacity: on ? 1 : 0.45,
        position: 'relative',
        zIndex: drag.isDragging ? 50 : undefined,
        transform: drag.transform
          ? `translate3d(${drag.transform.x}px, ${drag.transform.y}px, 0)`
          : undefined,
      }}
    >
      <DeskItem kind={device.kind} light={light} />
    </button>
  );
}

/** A merged person fans out into their devices; tap one to pick or unpick just that device. */
export function Fan({
  card,
  at,
  geo,
  renames,
  excluded,
  toggle,
  onSplit,
}: {
  card: Card;
  at: Placed;
  geo: Geo;
  renames: Record<string, string>;
  excluded: string[];
  toggle: (on: boolean, which: string[]) => void;
  onSplit: () => void;
}) {
  const n = card.devices.length;
  const lw = at.w;
  const small = 48;
  // Open towards the middle of the room so the fan never leaves it.
  const down = at.y < geo.H / 2;
  // Slide sideways when the fan would stick out of the scene.
  const half = Math.min(geo.W - 24, n * 72 + 110) / 2;
  const shift =
    at.x - half < 8 ? 8 - (at.x - half) : at.x + half > geo.W - 8 ? geo.W - 8 - (at.x + half) : 0;
  return (
    <motion.ul
      initial={{ opacity: 0, scale: 0.6 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.6 }}
      transition={{ type: 'spring', stiffness: 420, damping: 26 }}
      className="absolute left-1/2 m-0 flex list-none items-start gap-2 rounded-xl border border-edge bg-card p-2 shadow-[var(--elev-lg)]"
      style={{
        left: `calc(50% + ${shift}px)`,
        x: '-50%',
        [down ? 'top' : 'bottom']: at.h + 4,
        width: 'max-content',
        maxWidth: geo.W - 24,
        flexWrap: 'wrap',
        justifyContent: 'center',
        minWidth: Math.min(lw, n * 60),
      }}
    >
      {card.devices.map((d) => {
        const on = !excluded.includes(d.key);
        return (
          <li key={d.key} className="m-0">
            <button
              data-testid="device-orb"
              aria-pressed={on}
              aria-label={`${deviceName(d, renames)}: ${on ? 'picked' : 'not picked'}`}
              onClick={() => toggle(!on, [d.key])}
              className="flex w-16 flex-col items-center gap-0.5 text-text"
              style={{ opacity: on ? 1 : 0.5 }}
            >
              <span
                className="rounded-full"
                style={{ boxShadow: on ? `0 0 0 3px ${card.color}` : undefined }}
              >
                <Orb color={card.color} kind={d.kind} size={small} />
              </span>
              <span className="w-full truncate text-[11px] font-bold">
                {deviceName(d, renames)}
              </span>
            </button>
          </li>
        );
      })}
      <li className="m-0 self-center">
        <button onClick={onSplit} className="btn-ghost text-xs !text-text">
          <Split size={14} /> Split
        </button>
      </li>
    </motion.ul>
  );
}
