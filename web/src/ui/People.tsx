import { useState } from 'react';
import { motion, AnimatePresence } from 'motion/react';
import { DndContext, PointerSensor, useDraggable, useDroppable, useSensor, useSensors, type DragEndEvent } from '@dnd-kit/core';
import { Checkbox, DropdownMenu } from 'radix-ui';
import { Check, ChevronDown, Combine, Pencil, Split } from 'lucide-react';
import { patch, useBloop, type PeerView } from '../store.ts';
import { buildCards, deviceName, merge, rename, split, type Card, type Device } from '../lib/people.ts';
import { KindIcon, ProgressRing, useNow } from './bits.tsx';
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
      <div className="flex items-center gap-3 text-sm text-muted">
        <span>Send to</span>
        <button className="rounded-lg px-2 py-1 hover:bg-panel hover:text-white" onClick={() => patch({ excluded: excluded.filter((k) => !keys.includes(k)) })}>Select all</button>
        <button className="rounded-lg px-2 py-1 hover:bg-panel hover:text-white" onClick={() => patch({ excluded: [...new Set([...excluded, ...keys])] })}>Clear</button>
        {cards.length > 1 && <span className="hidden sm:inline">· Drag one card onto another to merge them into one person</span>}
      </div>
      <DndContext sensors={sensors} onDragEnd={onDragEnd}>
        <div className="flex flex-wrap gap-4">
          <AnimatePresence>
            {cards.map((c) => <PersonCard key={c.id} card={c} cards={cards} />)}
            {pending.map((p) => <PendingCard key={p.id} peer={p} />)}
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
    patch({ excluded: on ? excluded.filter((k) => !which.includes(k)) : [...new Set([...excluded, ...which])] });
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
        transform: drag.transform ? `translate(${drag.transform.x}px, ${drag.transform.y}px)` : undefined,
        zIndex: drag.isDragging ? 20 : undefined,
        boxShadow: drop.isOver && !drag.isDragging ? `0 0 0 4px ${card.color}` : `0 10px 40px -12px ${card.color}66`,
      }}
      className={`relative flex w-full flex-col gap-3 rounded-3xl border-2 bg-panel p-4 sm:w-72 ${selected ? '' : 'opacity-60'}`}
    >
      <div className="flex items-start gap-3">
        <div {...drag.listeners} {...drag.attributes} aria-label={`Drag ${card.name} onto another card to merge`} className="relative grid size-[76px] shrink-0 cursor-grab place-items-center rounded-full" style={{ background: `${card.color}22`, color: card.color }}>
          {progress > 0 && <ProgressRing value={progress} color={card.color} />}
          {single ? <KindIcon kind={single.kind} size={32} /> : <span className="font-display text-3xl font-bold">{card.name.slice(0, 1).toUpperCase()}</span>}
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
              className="w-full rounded-lg bg-ink px-2 py-1 font-display text-xl font-bold outline-none"
            />
          ) : (
            <h3 onDoubleClick={() => setEditing(true)} className="truncate font-display text-xl font-bold" title="Double-click to rename">{card.name}</h3>
          )}
          {(!single || card.name !== single.name) && <p className="text-sm text-muted">{single ? single.name : `${card.devices.length} devices`}</p>}
          {view && <ConnectionBadge view={view} />}
        </div>
        <Checkbox.Root
          checked={selected}
          onCheckedChange={(v) => toggle(v === true)}
          aria-label={`Send to ${card.name}`}
          className="grid size-7 shrink-0 place-items-center rounded-lg border-2 data-[state=checked]:border-transparent"
          style={{ background: selected ? card.color : undefined, borderColor: selected ? undefined : card.color }}
        >
          <Checkbox.Indicator><Check size={18} className="text-ink" strokeWidth={3} /></Checkbox.Indicator>
        </Checkbox.Root>
      </div>

      <div className="flex flex-wrap items-center gap-1 text-sm">
        <button onClick={() => setEditing(true)} className="flex items-center gap-1 rounded-lg px-2 py-1 text-muted hover:bg-ink hover:text-white"><Pencil size={14} /> Rename</button>
        {cards.length > 1 && <MergeMenu card={card} cards={cards} />}
        {card.group && (
          <button onClick={() => setExpanded((e) => !e)} aria-expanded={expanded} className="ml-auto flex items-center gap-1 rounded-lg px-2 py-1 text-muted hover:bg-ink hover:text-white">
            Devices <ChevronDown size={14} className={expanded ? 'rotate-180' : ''} />
          </button>
        )}
      </div>

      <AnimatePresence>
        {expanded && card.group && (
          <motion.ul initial={{ height: 0, opacity: 0 }} animate={{ height: 'auto', opacity: 1 }} exit={{ height: 0, opacity: 0 }} className="flex flex-col gap-2 overflow-hidden">
            {card.devices.map((d) => {
              const v = views(d);
              const on = !excluded.includes(d.key);
              return (
                <li key={d.key} className="flex items-center gap-2 rounded-xl bg-ink/60 p-2">
                  <KindIcon kind={d.kind} size={18} />
                  <span className="flex-1 truncate">{deviceName(d, renames)}</span>
                  {v && <ConnectionBadge view={v} compact />}
                  <input type="checkbox" checked={on} onChange={(e) => toggle(e.target.checked, [d.key])} aria-label={`Send to ${deviceName(d, renames)}`} className="size-5 accent-current" style={{ color: card.color }} />
                </li>
              );
            })}
            <li>
              <button onClick={() => patch({ groups: split(groups, card.group!.id) })} className="flex items-center gap-1 text-sm text-muted hover:text-white"><Split size={14} /> Split into separate devices</button>
            </li>
          </motion.ul>
        )}
      </AnimatePresence>
    </motion.article>
  );
}

export function MergeMenu({ card, cards, onDone }: { card: Card; cards: Card[]; onDone?: () => void }) {
  const groups = useBloop((s) => s.groups);
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger className="flex items-center gap-1 rounded-lg px-2 py-1 text-muted hover:bg-ink hover:text-white"><Combine size={14} /> Merge</DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content sideOffset={6} className="z-50 min-w-48 rounded-xl border border-line bg-panel p-1 shadow-xl">
          <DropdownMenu.Label className="px-3 py-1 text-xs text-muted">Merge {card.name} into…</DropdownMenu.Label>
          {cards.filter((c) => c.id !== card.id).map((c) => (
            <DropdownMenu.Item
              key={c.id}
              onSelect={() => {
                patch({ groups: merge(groups, card, c) });
                onDone?.();
              }}
              className="flex cursor-pointer items-center gap-2 rounded-lg px-3 py-2 outline-none data-[highlighted]:bg-ink"
            >
              <span className="size-3 rounded-full" style={{ background: c.color }} /> {c.name}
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
        <span data-testid="via" className={`rounded-full px-2 py-0.5 text-xs font-semibold ${view.via === 'direct' ? 'bg-lime/15 text-lime' : 'bg-cyan/15 text-cyan'}`}>
          {view.via === 'direct' ? '⚡ Direct' : '🌐 Relay'}
        </span>
      )}
      {!compact && view.emojis && (
        <span data-testid="emojis" title="Safety emojis: check they match on the other device" className="text-lg tracking-widest">{view.emojis.join('')}</span>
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
      className="flex w-full items-center gap-3 rounded-3xl border-2 border-dashed border-line bg-panel/50 p-4 sm:w-72"
    >
      <motion.div animate={{ scale: [1, 1.12, 1] }} transition={{ duration: 1.6, repeat: Infinity }} className="size-12 shrink-0 rounded-full bg-violet/30" />
      <p className="text-sm text-muted">
        {stuck ? 'Can’t reach this device. Your network may be blocking transfers. Try another network.' : peer.state === 'verifying' ? 'Checking the room code…' : 'Connecting…'}
      </p>
    </motion.article>
  );
}
