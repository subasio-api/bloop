import { lazy, useState } from 'react';
import { useDraggable, useDroppable } from '@dnd-kit/core';
import { motion, AnimatePresence, useReducedMotion } from 'motion/react';
import { Check } from 'lucide-react';
import { patch } from '../../store.ts';
import { useSlice } from '../useSlice.ts';
import {
  deviceName,
  effectiveExcluded,
  rename,
  setSelected,
  split,
  type Card,
  type Device,
} from '../../lib/people.ts';
import { doorAt, type Geo, type Placed } from '../../lib/scene.ts';
import { current } from '../hooks.ts';
import { Optional } from '../Optional.tsx';
import { RequestDialog } from '../RequestDialog.tsx';
import { Avatar } from '../RoomParts.tsx';
import { ConnectionBadge, ScoreBadge, SecurityLock, VerifiedBadge } from './badges.tsx';
import { DeskDevice, Fan } from './devices.tsx';
import { OrbMenu } from './menus.tsx';
import { NameTag } from './NameTag.tsx';
import { keyOf } from './ids.ts';
import { useFileDrop } from './useFileDrop.ts';

// "Devices and safety" is fetched the first time someone opens it.
const PersonDialog = lazy(() =>
  import('../PersonDialog.tsx').then((m) => ({ default: m.PersonDialog })),
);

export function PersonDesk({
  card,
  cards,
  at,
  geo,
  dragging,
  hovered,
  armed,
  expanded,
  setExpanded,
  justDragged,
  mergeMode,
  deviceDragging,
  onShove,
}: {
  card: Card;
  cards: Card[];
  at: Placed;
  geo: Geo;
  dragging: boolean;
  hovered: boolean;
  armed: boolean;
  expanded: boolean;
  setExpanded: (on: boolean) => void;
  justDragged: () => boolean;
  mergeMode: boolean;
  deviceDragging: boolean;
  onShove: (how: 'closer' | 'back') => void;
}) {
  const { peers, excluded: savedExcluded, sending, groups, renames, verified, game } = useSlice(
    'peers',
    'excluded',
    'sending',
    'groups',
    'renames',
    'verified',
    'game',
  );
  const presentKeys = cards.flatMap((c) => c.devices.map((d) => d.key));
  const excluded = effectiveExcluded(presentKeys, savedExcluded);
  const calm = useReducedMotion();
  // Rounds won in the current game, shown as a small badge on the person's desk.
  const score =
    game && game.phase !== 'invited' && card.devices.some((d) => game.players.includes(d.key))
      ? card.devices.reduce((n, d) => n + (game.scores[d.key] ?? 0), 0)
      : undefined;
  const drag = useDraggable({ id: card.id, data: { size: at.h } });
  const drop = useDroppable({ id: card.id });
  const [editing, setEditing] = useState(false);
  // Stays undefined until first opened, so the dialog's code isn't fetched before that.
  const [details, setDetails] = useState<boolean>();
  const [asking, setAsking] = useState(false);
  const keys = card.devices.map((d) => d.key);
  const files = useFileDrop(keys);
  const selected = keys.every((k) => !excluded.includes(k));
  const progress = Math.max(0, ...keys.map((k) => sending[k] ?? 0));
  const viewOf = (d: Device) => Object.values(peers).find((p) => p.device?.key === d.key);
  const view = viewOf(card.devices[0]);
  const toggle = (on: boolean, which = keys) =>
    patch({ excluded: setSelected(savedExcluded, which, on) });
  const door = doorAt(geo);

  const save = (name: string) => {
    setEditing(false);
    if (!name.trim() || name === card.name) return;
    const [g, r] = rename(groups, renames, card, name.trim().slice(0, 40));
    patch({ groups: g, renames: r });
  };

  const glow = files.over
    ? `0 0 0 3px var(--card), 0 0 0 6px ${card.color}, 0 0 28px 8px ${card.color}`
    : armed
      ? `0 0 0 4px var(--text), 0 0 24px 6px ${card.color}`
      : hovered
        ? `0 0 0 3px ${card.color}`
        : selected
          ? `0 0 0 3px var(--card), 0 0 0 5px ${card.color}, 0 0 18px 3px ${card.color}`
          : undefined;

  return (
    <div
      ref={(n) => {
        drag.setNodeRef(n);
        drop.setNodeRef(n);
      }}
      data-testid="person-card"
      data-name={card.name}
      data-key={keyOf(card)}
      data-col={at.c}
      data-row={at.r}
      data-selected={selected}
      data-file-over={files.over || undefined}
      {...files.handlers}
      className="absolute"
      style={{
        left: at.x,
        top: at.y,
        width: at.w,
        height: at.h,
        zIndex: dragging || deviceDragging ? 40 : expanded ? 30 : 10,
        transform: drag.transform
          ? `translate3d(${drag.transform.x}px, ${drag.transform.y}px, 0)`
          : undefined,
        transition: dragging
          ? 'none'
          : 'left 250ms cubic-bezier(.2,.8,.2,1), top 250ms cubic-bezier(.2,.8,.2,1)',
      }}
    >
      <motion.div
        // A new arrival walks in through the door (instant with Reduce effects).
        initial={calm ? false : { x: door.x - at.x, y: door.y - at.y, scale: 0.5, opacity: 0 }}
        animate={{ x: 0, y: 0, scale: dragging ? 1.04 : 1, opacity: 1 }}
        exit={{ scale: 0.6, opacity: 0 }}
        transition={{ duration: 0.4, ease: 'easeOut' }}
        className="relative size-full"
      >
        <div
          className="desk-top absolute flex items-center justify-center gap-1"
          style={{
            left: 6,
            right: 6,
            top: 0,
            height: at.h * 0.42,
            opacity: selected ? 1 : 0.6,
            boxShadow: glow ?? undefined,
            transition: 'box-shadow 150ms, opacity 150ms',
          }}
        >
          {progress > 0 && (
            <span
              className="absolute inset-x-2 -bottom-1 h-1 overflow-hidden rounded-full bg-bg2"
              aria-hidden
            >
              <span
                className="block h-full rounded-full"
                style={{ width: `${Math.round(progress * 100)}%`, background: card.color }}
              />
            </span>
          )}
          {progress > 0 && progress < 1 && (
            <button
              data-testid="cancel-send"
              aria-label={`Cancel sending to ${card.name}`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => keys.forEach((k) => current.mesh?.sender.cancel(k))}
              className="absolute -right-2 -top-3 z-10 grid min-h-11 min-w-11 place-items-center rounded-full bg-card px-2 text-xs font-bold shadow"
            >
              Cancel
            </button>
          )}
          {card.devices.map((d) => {
            const v = viewOf(d);
            const on = !excluded.includes(d.key);
            return (
              <DeskDevice
                key={d.key}
                device={d}
                label={deviceName(d, renames)}
                on={on}
                light={!v?.via ? 'none' : v.via === 'relay' ? 'relay' : 'direct'}
                onToggle={() => {
                  if (!justDragged()) toggle(!on, [d.key]);
                }}
              />
            );
          })}
        </div>

        <button
          {...drag.listeners}
          {...drag.attributes}
          aria-pressed={selected}
          aria-label={`${card.name}: ${selected ? 'picked' : 'not picked'}. Tap to ${selected ? 'unpick' : 'pick'}, or drag to move`}
          onClick={() => {
            if (!justDragged()) toggle(!selected);
          }}
          className="absolute left-1/2 grid size-11 -translate-x-1/2 cursor-grab touch-none place-items-center rounded-full outline-offset-2 active:cursor-grabbing"
          style={{ top: at.h * 0.36 - 4, opacity: selected ? 1 : 0.6 }}
        >
          <Avatar color={card.color} size={36} />
        </button>
        {selected && (
          <span
            aria-hidden
            className="absolute grid size-5 place-items-center rounded-full border border-edge bg-card text-text"
            style={{ left: at.w / 2 + 16, top: at.h * 0.36 }}
          >
            <Check size={12} strokeWidth={4} />
          </span>
        )}
        {armed && (
          <span
            className="absolute left-1/2 -translate-x-1/2 whitespace-nowrap rounded-full bg-text px-2 text-xs font-extrabold text-card"
            style={{ top: at.h * 0.2 }}
          >
            Merge
          </span>
        )}
        {details !== undefined && (
          <Optional>
            <PersonDialog card={card} cards={cards} open={details} onOpenChange={setDetails} />
          </Optional>
        )}
        <RequestDialog card={card} open={asking} onOpenChange={setAsking} />
        {!mergeMode && (
          <span className="absolute right-0 top-0 size-6">
            <OrbMenu
              card={card}
              cards={cards}
              onRename={() => setEditing(true)}
              onDetails={() => setDetails(true)}
              onAsk={() => setAsking(true)}
              onShove={onShove}
            />
          </span>
        )}

        <div
          className="absolute left-1/2 flex -translate-x-1/2 flex-col items-center gap-0.5"
          style={{ top: at.h * 0.72 }}
        >
          <NameTag
            name={card.name}
            editing={editing}
            onEdit={() => setEditing(true)}
            onSave={save}
            onCancel={() => setEditing(false)}
          />
          <div className="flex items-center gap-1">
            {view && <ConnectionBadge view={view} />}
            {view && <SecurityLock view={view} name={card.name} />}
            {view?.device && verified.includes(view.device.key) && <VerifiedBadge />}
            {score !== undefined && <ScoreBadge score={score} />}
            {card.group && (
              <button
                onClick={() => setExpanded(!expanded)}
                aria-expanded={expanded}
                aria-label={`${expanded ? 'Hide' : 'Show'} ${card.devices.length} devices of ${card.name}`}
                className="rounded-full border border-edge bg-card px-1.5 text-[11px] font-extrabold text-text"
              >
                {card.devices.length}
              </button>
            )}
          </div>
        </div>
      </motion.div>

      <AnimatePresence>
        {expanded && card.group && (
          <Fan
            card={card}
            at={at}
            geo={geo}
            renames={renames}
            excluded={excluded}
            toggle={toggle}
            onSplit={() => {
              setExpanded(false);
              patch({ groups: split(groups, card.group!.id) });
            }}
          />
        )}
      </AnimatePresence>
    </div>
  );
}
