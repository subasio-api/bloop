import { useState } from 'react';
import { motion, AnimatePresence } from 'motion/react';
import {
  DndContext,
  PointerSensor,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core';
import { Checkbox, DropdownMenu } from 'radix-ui';
import { Check, ChevronDown, Combine, Globe, Pencil, Split, Zap } from 'lucide-react';
import { patch, useBloop, type PeerView } from '../store.ts';
import {
  buildCards,
  deviceName,
  merge,
  onColor,
  rename,
  split,
  tint,
  type Card,
  type Device,
} from '../lib/people.ts';
import { Blob, KindIcon, ProgressRing, useNow } from './bits.tsx';
import { useDevices } from './hooks.ts';

export function People() {
  const { peers, groups, renames, excluded } = useBloop();
  const devices = useDevices();
  const cards = buildCards(devices, groups, renames);
  const pending = Object.values(peers).filter((p) => p.state !== 'connected');
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 8 } }));
  const keys = devices.map((d) => d.key);

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    const from = cards.find((c) => c.id === active.id);
    const onto = cards.find((c) => c.id === over?.id);
    if (from && onto && from !== onto) patch({ groups: merge(groups, from, onto) });
  };

  if (!cards.length && !pending.length) return null;
  return (
    <section aria-label="People in this room" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
        <span className="font-display text-xl text-text">Send to</span>
        <button
          className="btn-ghost"
          onClick={() => patch({ excluded: excluded.filter((k) => !keys.includes(k)) })}
        >
          Select all
        </button>
        <button
          className="btn-ghost"
          onClick={() => patch({ excluded: [...new Set([...excluded, ...keys])] })}
        >
          Clear
        </button>
        {cards.length > 1 && (
          <span className="hidden sm:inline">
            · Drag one card onto another to merge them into one person
          </span>
        )}
      </div>
      <DndContext sensors={sensors} onDragEnd={onDragEnd}>
        <div className="flex flex-wrap gap-4">
          <AnimatePresence>
            {cards.map((c) => (
              <PersonCard key={c.id} card={c} cards={cards} />
            ))}
            {pending.map((p) => (
              <PendingCard key={p.id} peer={p} />
            ))}
          </AnimatePresence>
        </div>
      </DndContext>
    </section>
  );
}

function useCardState(card: Card) {
  const { peers, excluded, sending } = useBloop();
  const views = (d: Device) => Object.values(peers).find((p) => p.device?.key === d.key);
  const keys = card.devices.map((d) => d.key);
  const selected = keys.every((k) => !excluded.includes(k));
  const toggle = (on: boolean, which = keys) =>
    patch({
      excluded: on
        ? excluded.filter((k) => !which.includes(k))
        : [...new Set([...excluded, ...which])],
    });
  const progress = Math.max(0, ...keys.map((k) => sending[k] ?? 0));
  return { views, selected, toggle, progress, excluded };
}

function PersonCard({ card, cards }: { card: Card; cards: Card[] }) {
  const { groups, renames } = useBloop();
  const { views, selected, toggle, progress, excluded } = useCardState(card);
  const [editing, setEditing] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const drag = useDraggable({ id: card.id });
  const drop = useDroppable({ id: card.id });
  const single = card.devices.length === 1 ? card.devices[0] : undefined;
  const view = single && views(single);

  const save = (name: string) => {
    setEditing(false);
    if (!name.trim() || name === card.name) return;
    const [g, r] = rename(groups, renames, card, name.trim().slice(0, 40));
    patch({ groups: g, renames: r });
  };

  return (
    <motion.article
      layout
      initial={{ opacity: 0, scale: 0.6, y: 20 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.6 }}
      transition={{ type: 'spring', stiffness: 380, damping: 22 }}
      ref={(n) => {
        drag.setNodeRef(n);
        drop.setNodeRef(n);
      }}
      data-testid="person-card"
      data-name={card.name}
      style={{
        borderColor: card.color,
        background: `linear-gradient(160deg, ${tint(card.color, 38)}, ${tint(card.color, 18)})`,
        transform: drag.transform
          ? `translate(${drag.transform.x}px, ${drag.transform.y}px)`
          : undefined,
        zIndex: drag.isDragging ? 20 : undefined,
        boxShadow:
          drop.isOver && !drag.isDragging
            ? `0 0 0 5px ${card.color}`
            : `var(--elev), 0 5px 0 ${card.color}`,
      }}
      className={`relative flex w-full flex-col gap-3 rounded-3xl border-[3px] p-4 text-text sm:w-80 ${selected ? '' : 'opacity-70 saturate-50'}`}
    >
      <div className="flex items-start gap-3">
        <div
          {...drag.listeners}
          {...drag.attributes}
          aria-label={`Drag ${card.name} onto another card to merge`}
          className="relative grid size-[84px] shrink-0 cursor-grab place-items-center touch-none"
        >
          {progress > 0 && <ProgressRing value={progress} color="var(--text)" size={84} />}
          <Blob
            color={card.color}
            kind={single?.kind}
            size={64}
            active={progress > 0}
            seed={card.id.charCodeAt(0)}
          />
        </div>
        <div className="min-w-0 flex-1">
          {editing ? (
            <input
              autoFocus
              defaultValue={card.name}
              aria-label="New name"
              onBlur={(e) => save(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') save(e.currentTarget.value);
                if (e.key === 'Escape') setEditing(false);
              }}
              className="w-full rounded-lg border-2 border-edge bg-card px-2 py-1 font-display text-xl text-text outline-none"
            />
          ) : (
            <h3
              onDoubleClick={() => setEditing(true)}
              className="truncate font-display text-xl"
              title="Double-click to rename"
            >
              {card.name}
            </h3>
          )}
          {(!single || card.name !== single.name) && (
            <p className="text-sm text-muted">
              {single ? single.name : `${card.devices.length} devices`}
            </p>
          )}
          {view && <ConnectionBadge view={view} />}
        </div>
        <Checkbox.Root
          checked={selected}
          onCheckedChange={(v) => toggle(v === true)}
          aria-label={`Send to ${card.name}`}
          className="grid size-8 shrink-0 place-items-center rounded-xl border-[3px] border-edge bg-card"
          style={{ background: selected ? card.color : undefined, color: onColor(card.color) }}
        >
          <Checkbox.Indicator>
            <Check size={20} strokeWidth={4} />
          </Checkbox.Indicator>
        </Checkbox.Root>
      </div>

      <div className="flex flex-wrap items-center gap-1 text-sm">
        <button onClick={() => setEditing(true)} className="btn-ghost !text-text">
          <Pencil size={14} /> Rename
        </button>
        {cards.length > 1 && <MergeMenu card={card} cards={cards} />}
        {card.group && (
          <button
            onClick={() => setExpanded((e) => !e)}
            aria-expanded={expanded}
            className="btn-ghost ml-auto !text-text"
          >
            Devices <ChevronDown size={14} className={expanded ? 'rotate-180' : ''} />
          </button>
        )}
      </div>

      <AnimatePresence>
        {expanded && card.group && (
          <motion.ul
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: 'auto', opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            className="flex flex-col gap-2 overflow-hidden"
          >
            {card.devices.map((d) => {
              const v = views(d);
              const on = !excluded.includes(d.key);
              return (
                <li key={d.key} className="flex items-center gap-2 rounded-xl bg-card p-2">
                  <KindIcon kind={d.kind} size={18} />
                  <span className="flex-1 truncate">{deviceName(d, renames)}</span>
                  {v && <ConnectionBadge view={v} compact />}
                  <input
                    type="checkbox"
                    checked={on}
                    onChange={(e) => toggle(e.target.checked, [d.key])}
                    aria-label={`Send to ${deviceName(d, renames)}`}
                    className="size-5 accent-current"
                    style={{ color: card.color }}
                  />
                </li>
              );
            })}
            <li>
              <button
                onClick={() => patch({ groups: split(groups, card.group!.id) })}
                className="btn-ghost text-sm !text-text"
              >
                <Split size={14} /> Split into separate devices
              </button>
            </li>
          </motion.ul>
        )}
      </AnimatePresence>
    </motion.article>
  );
}

export function MergeMenu({
  card,
  cards,
  onDone,
}: {
  card: Card;
  cards: Card[];
  onDone?: () => void;
}) {
  const groups = useBloop((s) => s.groups);
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger className="btn-ghost !text-text">
        <Combine size={14} /> Merge
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          sideOffset={6}
          className="z-50 min-w-48 rounded-2xl border-[3px] border-edge bg-card p-1.5 text-text shadow-[var(--elev-lg)]"
        >
          <DropdownMenu.Label className="px-3 py-1 text-xs font-extrabold text-muted">
            Merge {card.name} into…
          </DropdownMenu.Label>
          {cards
            .filter((c) => c.id !== card.id)
            .map((c) => (
              <DropdownMenu.Item
                key={c.id}
                onSelect={() => {
                  patch({ groups: merge(groups, card, c) });
                  onDone?.();
                }}
                className="flex cursor-pointer items-center gap-2 rounded-lg px-3 py-2 outline-none data-[highlighted]:bg-bg2"
              >
                <span
                  className="size-4 rounded-full border-2 border-edge"
                  style={{ background: c.color }}
                />{' '}
                {c.name}
              </DropdownMenu.Item>
            ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

function ConnectionBadge({ view, compact }: { view: PeerView; compact?: boolean }) {
  return (
    <div className="mt-1 flex flex-wrap items-center gap-2 text-sm">
      {view.via && (
        <span
          data-testid="via"
          className={`rounded-full border-2 border-edge px-2 py-0.5 text-xs font-extrabold ${view.via === 'direct' ? 'bg-lime text-on-lime' : 'bg-cyan text-on-cyan'}`}
        >
          {view.via === 'direct' ? (
            <Zap size={12} aria-hidden className="mr-1 inline" />
          ) : (
            <Globe size={12} aria-hidden className="mr-1 inline" />
          )}
          {view.via === 'direct' ? 'Direct' : 'Relay'}
        </span>
      )}
      {!compact && view.code && (
        <span
          data-testid="safety-code"
          title="Safety code: check it matches on the other device"
          className="text-sm font-bold"
        >
          {view.code.map((t) => t.label).join(', ')}
        </span>
      )}
    </div>
  );
}

function PendingCard({ peer }: { peer: PeerView }) {
  const now = useNow(2000);
  const stuck = now - peer.since > 20_000;
  return (
    <motion.article
      layout
      initial={{ opacity: 0, scale: 0.6 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.6 }}
      className="flex w-full items-center gap-3 rounded-3xl border-[3px] border-dashed border-violet bg-card p-4 text-text sm:w-80"
    >
      <motion.div
        animate={{ scale: [1, 1.12, 1] }}
        transition={{ duration: 1.6, repeat: Infinity }}
        className="shrink-0"
      >
        <Blob color="var(--c-violet)" size={48} seed={2} />
      </motion.div>
      <p className="text-sm font-bold text-muted">
        {stuck
          ? 'Can’t reach this device. Your network may be blocking transfers. Try another network.'
          : peer.state === 'verifying'
            ? 'Checking the room code…'
            : 'Connecting…'}
      </p>
    </motion.article>
  );
}
