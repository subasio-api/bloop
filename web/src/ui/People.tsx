import { lazy, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { motion, AnimatePresence, useReducedMotion } from 'motion/react';
import {
  DndContext,
  PointerSensor,
  pointerWithin,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
} from '@dnd-kit/core';
import { DropdownMenu, Popover } from 'radix-ui';
import {
  ArrowDown,
  ArrowUp,
  Check,
  Combine,
  FileUp,
  Gamepad2,
  Globe,
  Trophy,
  Lock,
  Palette,
  ShieldCheck,
  MoreHorizontal,
  Pencil,
  Split,
  Wand2,
  Zap,
} from 'lucide-react';
import { patch, useBloop, type PeerView } from '../store.ts';
import {
  buildCards,
  cleanName,
  deviceName,
  effectiveExcluded,
  merge,
  moveDevice,
  rename,
  setSelected,
  split,
  splitOut,
  type Card,
  type Device,
} from '../lib/people.ts';
import {
  backSpot,
  closerSpot,
  doorAt,
  geometry,
  nearestFree,
  place,
  rectOf,
  snap,
  type Geo,
  type Placed,
} from '../lib/scene.ts';
import { useNow } from './bits.tsx';
import { Orb } from './Orb.tsx';
import { Avatar, Cables, DeskItem, Floor } from './RoomParts.tsx';
import { SecurityBody } from './Security.tsx';
import { PersonDialog } from './PersonDialog.tsx';
import { RequestDialog } from './RequestDialog.tsx';
import { current, useDevices } from './hooks.ts';
import { CopyButton } from './CopyButton.tsx';
import { sendFilesTo } from './send.ts';
import { isDefault } from '../lib/decor.ts';
import { starterItems } from '../lib/furniture.ts';
import { ROUTE_EXPLAIN, ROUTE_LABEL } from '../lib/route.ts';

import { Optional } from './Optional.tsx';

// The decorate editor and the wallpapers are only fetched once someone uses them.
const DecorLayer = lazy(() => import('./decor/Layer.tsx'));
const Furniture = lazy(() => import('./decor/Furniture.tsx'));
const DecorEditor = lazy(() => import('./decor/Editor.tsx'));
// Games load the first time someone opens the menu or is challenged.
const Games = lazy(() => import('./games/Games.tsx'));

/** The card's spot is saved under its first device key, so it follows the person across reloads. */
const keyOf = (c: Card) => c.group?.members[0] ?? c.devices[0].key;

/** A merge target needs the pointer to rest on it this long, so moving past an orb never merges. */
const MERGE_HOLD_MS = 400;

function useWidth() {
  // The scene only exists once someone is here, so the element arrives (and is measured) later.
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    if (!el) return;
    const read = () => {
      const next = Math.round(el.getBoundingClientRect().width);
      // A hidden tab measures 0: keep the last width so the desks don't leave and walk in again.
      if (next) setW(next);
    };
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [el]);
  return [el, setEl, w] as const;
}

const onResize = (changed: () => void) => {
  window.addEventListener('resize', changed);
  return () => window.removeEventListener('resize', changed);
};
/**
 * The tallest the room may be so the send bar and the top of the feed share its screen: the window
 * minus everything else in the side-by-side desktop layout. It follows the window only, so opening
 * a panel never re-grids the furniture. 0 means keep the room compact (phones and tablets).
 */
const roomHeight = () => (window.innerWidth >= 1024 ? Math.max(336, window.innerHeight - 420) : 0);

/** Draggable devices have ids of their own, so they never collide with a desk's id. */
const DEVICE_PREFIX = 'dev:';
const isDevice = (id: unknown) => String(id).startsWith(DEVICE_PREFIX);

// Moving an orb should only be fooled by an orb under the pointer, never by the orb itself.
const overOthers: CollisionDetection = (args) =>
  pointerWithin({
    ...args,
    droppableContainers: args.droppableContainers.filter((c) => c.id !== args.active?.id),
  });

export function People() {
  const { peers, groups, renames, excluded, layout, sending } = useBloop();
  const devices = useDevices();
  const cards = buildCards(devices, groups, renames);
  const pending = Object.values(peers).filter((p) => p.state !== 'connected' && !p.held);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 8 } }));
  const keys = devices.map((d) => d.key);
  const [scene, sceneRef, width] = useWidth();
  const maxH = useSyncExternalStore(onResize, roomHeight);
  const geo = useMemo(
    () => (width ? geometry(width, cards.length, maxH) : undefined),
    [width, cards.length, maxH],
  );
  // A crowded desktop room scrolls in place, starting at your own desk (the bottom).
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight });
  }, [geo?.H]);
  const [dragging, setDragging] = useState<string>();
  const [hover, setHover] = useState<string>();
  const [armed, setArmed] = useState<string>();
  const hold = useRef<number>(undefined);
  const lastDrag = useRef(0);
  const [expanded, setExpanded] = useState<string>();
  const { host, decor, roomDecor, reduceDecor, decorating, gaming, game } = useBloop();
  const calmMotion = useReducedMotion();
  const [stickerId, setStickerId] = useState<string>();
  // The host sees (and edits) their own style; everyone else sees what the host sent.
  const look = host ? decor : roomDecor;
  const calm = reduceDecor || !!calmMotion;
  const editing = host && decorating;

  // `cards` is rebuilt every render, so the layout is recomputed only when who is here, or where, changes.
  const who = cards.map((c) => `${c.id}:${keyOf(c)}`).join();
  const placed = useMemo(
    () =>
      geo
        ? place(
            geo,
            who
              .split(',')
              .filter(Boolean)
              .map((s) => {
                const [id, key] = s.split(':');
                return { id, spot: layout[key] };
              }),
          )
        : {},
    [geo, layout, who],
  );

  const stopHold = () => {
    window.clearTimeout(hold.current);
    setHover(undefined);
    setArmed(undefined);
  };

  const onDragOver = ({ active, over }: DragOverEvent) => {
    window.clearTimeout(hold.current);
    setArmed(undefined);
    setHover(over ? String(over.id) : undefined);
    // A single device merges the moment it lands; a whole desk must rest on the target first.
    if (over && !isDevice(active.id))
      hold.current = window.setTimeout(() => setArmed(String(over.id)), MERGE_HOLD_MS);
  };

  /** A device dropped on another person's desk joins them; dropped on the floor it splits off. */
  const dropDevice = ({ active, over }: DragEndEvent) => {
    const key = String(active.id).slice(DEVICE_PREFIX.length);
    const from = cards.find((c) => c.devices.some((d) => d.key === key));
    if (!from || !geo) return;
    const onto = over ? cards.find((c) => c.id === over.id) : undefined;
    if (onto) {
      if (onto !== from) patch({ groups: moveDevice(groups, key, onto) });
      return;
    }
    if (!from.group) return; // a lone device has nothing to split from
    const next = splitOut(groups, key);
    const box = scene?.getBoundingClientRect();
    const rect = active.rect.current.translated;
    const nextLayout = { ...layout };
    // The person keeps their desk even if the device that named their spot just left.
    const remaining = next.find((g) => g.id === from.group!.id);
    if (remaining && layout[keyOf(from)]) nextLayout[remaining.members[0]] = layout[keyOf(from)];
    if (box && rect) {
      const want = snap(geo, rect.left - box.left - geo.cell, rect.top - box.top - geo.cell * 0.4);
      const others = [geo.you, ...Object.values(placed)];
      const spot = nearestFree(geo, want, others);
      if (spot) nextLayout[key] = { c: spot.c, r: spot.r };
    }
    patch({ groups: next, layout: nextLayout });
  };

  /** "Bring closer" / "Move to back": the desk goes to the nearest free spot there. */
  const shove = (card: Card, how: 'closer' | 'back') => {
    if (!geo || !placed[card.id]) return;
    const from = placed[card.id];
    const others = [
      geo.you,
      ...Object.entries(placed)
        .filter(([id]) => id !== card.id)
        .map(([, p]) => p),
    ];
    const spot = how === 'closer' ? closerSpot(geo, others) : backSpot(geo, from, others);
    if (spot) patch({ layout: { ...layout, [keyOf(card)]: { c: spot.c, r: spot.r } } });
  };

  const onDragEnd = (e: DragEndEvent) => {
    const { active, over } = e;
    const wasArmed = armed;
    stopHold();
    setDragging(undefined);
    lastDrag.current = Date.now();
    if (isDevice(active.id)) {
      dropDevice(e);
      return;
    }
    const from = cards.find((c) => c.id === active.id);
    if (!from || !geo) return;
    const onto = over && over.id === wasArmed ? cards.find((c) => c.id === over.id) : undefined;
    if (onto && onto !== from) {
      patch({ groups: merge(groups, from, onto) });
      return;
    }
    // Otherwise it was a move: the desk snaps to the grid, and never lands on another desk.
    const rect = active.rect.current.translated;
    const box = scene?.getBoundingClientRect();
    const was = placed[from.id];
    if (!rect || !box || !was) return;
    // The dragged element is the avatar button; its offset inside the desk is fixed, so move the desk by the drag distance.
    const start = active.rect.current.initial;
    const dx = start ? rect.left - start.left : 0;
    const dy = start ? rect.top - start.top : 0;
    const want = snap(geo, was.x + dx, was.y + dy);
    const others = [
      geo.you,
      ...Object.entries(placed)
        .filter(([id]) => id !== from.id)
        .map(([, p]) => p),
    ];
    const spot = nearestFree(geo, want, others) ?? was;
    patch({ layout: { ...layout, [keyOf(from)]: { c: spot.c, r: spot.r } } });
  };

  // With nobody left there is nobody to play with: don't leave a finished game waiting for the next arrival.
  const alone = !cards.length;
  useEffect(() => {
    if (alone) patch({ game: undefined, gaming: false });
  }, [alone]);

  if (!cards.length && !pending.length) return null;
  return (
    <section aria-label="People in this room" className="flex flex-col gap-3 lg:gap-2">
      {/* On phones the room comes first and these tools sit under it. */}
      <div className="flex flex-wrap items-center gap-2 text-sm text-muted max-lg:order-1">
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
        <p
          title="Tap a person to pick them. Drag a desk to move it. Hold one desk on another to merge them."
          className="max-lg:order-1 max-lg:w-full lg:min-w-0 lg:flex-1 lg:truncate"
        >
          Tap a person to pick them. Drag a desk to move it.
          {cards.length > 1 && ' Hold one desk on another to merge them.'}
        </p>
        <button
          className="btn-ghost ml-auto"
          aria-pressed={gaming}
          title="Play a game with someone here"
          onClick={() => patch({ gaming: !gaming })}
        >
          <Gamepad2 size={14} /> Games
        </button>
        <button
          className="btn-ghost"
          aria-pressed={decorating}
          title="Change how the room looks"
          onClick={() => patch({ decorating: !decorating })}
        >
          <Palette size={14} /> Decorate
        </button>
        <button
          className="btn-ghost"
          title="Put everyone back in their default places"
          onClick={() => patch({ layout: {} })}
        >
          <Wand2 size={14} /> Tidy up
        </button>
      </div>
      <DndContext
        sensors={sensors}
        collisionDetection={overOthers}
        onDragStart={({ active }) => setDragging(String(active.id))}
        onDragOver={onDragOver}
        onDragEnd={onDragEnd}
        onDragCancel={() => {
          stopHold();
          setDragging(undefined);
        }}
      >
        <div
          ref={scroller}
          className="rounded-xl lg:overflow-y-auto"
          style={{ maxHeight: maxH || undefined }}
        >
          <div
            ref={sceneRef}
            data-testid="scene"
            data-ring-color={look?.ring ?? 'cyan'}
            className="relative isolate w-full select-none overflow-hidden rounded-xl border border-edge"
            style={{
              height: geo?.H ?? 336,
              boxShadow: 'var(--elev)',
              ['--ring-color' as string]: `var(--c-${look?.ring ?? 'cyan'})`,
            }}
          >
            {geo && <Floor geo={geo} floor={look?.floor} />}
            {geo && (
              <Optional>
                <Furniture
                  geo={geo}
                  items={look?.items ?? starterItems(geo)}
                  desks={[geo.you, ...Object.values(placed)]}
                  editable={editing}
                  selected={stickerId}
                  onSelect={setStickerId}
                  onPlay={() => patch({ gaming: true })}
                  onChange={(items) => current.mesh?.messages.setDecor({ ...(look ?? decor), items })}
                />
              </Optional>
            )}
            {look && (!isDefault(look) || editing) && (
              <Optional>
                <DecorLayer
                  decor={look}
                  calm={calm}
                  editable={editing}
                  selected={stickerId}
                  onSelect={setStickerId}
                  onChange={(d) => current.mesh?.messages.setDecor(d)}
                />
              </Optional>
            )}
            {geo && (
              <>
                <Cables
                  geo={geo}
                  you={rectOf(geo, geo.you)}
                  desks={cards.flatMap((c) =>
                    placed[c.id]
                      ? [
                          {
                            id: c.id,
                            at: placed[c.id],
                            color: c.color,
                            busy: c.devices.some((d) => (sending[d.key] ?? 0) > 0),
                          },
                        ]
                      : [],
                  )}
                />
                <YouDesk geo={geo} />
                <AnimatePresence>
                  {cards.map((c) => {
                    const p = placed[c.id];
                    return (
                      p && (
                        <PersonDesk
                          key={c.id}
                          card={c}
                          cards={cards}
                          at={p}
                          geo={geo}
                          dragging={dragging === c.id}
                          hovered={hover === c.id && dragging !== c.id}
                          armed={armed === c.id && dragging !== c.id}
                          expanded={expanded === c.id}
                          setExpanded={(on) => setExpanded(on ? c.id : undefined)}
                          justDragged={() => Date.now() - lastDrag.current < 250}
                          mergeMode={dragging !== undefined}
                          deviceDragging={
                            !!dragging &&
                            isDevice(dragging) &&
                            c.devices.some((d) => dragging === DEVICE_PREFIX + d.key)
                          }
                          onShove={(how) => shove(c, how)}
                        />
                      )
                    );
                  })}
                </AnimatePresence>
              </>
            )}
          </div>
        </div>
      </DndContext>

      {(gaming || game) && (
        <Optional>
          <Games />
        </Optional>
      )}

      {decorating && (
        <Optional>
          <DecorEditor
            host={host}
            geo={geo}
            desks={geo ? [geo.you, ...Object.values(placed)] : []}
            selected={stickerId}
            onSelect={setStickerId}
            onClose={() => patch({ decorating: false })}
          />
        </Optional>
      )}

      {pending.length > 0 && (
        <div className="flex flex-wrap gap-3">
          <AnimatePresence>
            {pending.map((p) => (
              <PendingChip key={p.id} peer={p} />
            ))}
          </AnimatePresence>
        </div>
      )}
    </section>
  );
}

/** Your own desk, front and centre at the bottom of the room. */
function YouDesk({ geo }: { geo: Geo }) {
  const me = useBloop((s) => s.me);
  const myName = useBloop((s) => cleanName(s.userName));
  const score = useBloop((s) =>
    s.game && s.game.phase !== 'invited' && me && s.game.players.includes(me.key)
      ? (s.game.scores[me.key] ?? 0)
      : undefined,
  );
  const at = rectOf(geo, geo.you);
  return (
    <div
      data-testid="you-orb"
      className="absolute z-10"
      style={{ left: at.x, top: at.y, width: at.w, height: at.h }}
    >
      <div
        className="desk-top absolute grid place-items-center"
        style={{ left: 6, right: 6, top: 0, height: at.h * 0.42 }}
      >
        {me?.kind && <DeskItem kind={me.kind} light="direct" />}
      </div>
      <span className="absolute left-1/2 -translate-x-1/2" style={{ top: at.h * 0.36 }}>
        <Avatar color="var(--c-violet)" size={36} />
      </span>
      <div
        className="absolute left-1/2 flex -translate-x-1/2 flex-col items-center gap-0.5"
        style={{ top: at.h * 0.72 }}
      >
        <span className="rounded-full bg-card px-2 text-sm font-extrabold leading-tight text-text">
          {myName ? `${myName} (you)` : 'You'}
        </span>
        {score !== undefined && (
          <span
            data-testid="score"
            title="Rounds won in this game"
            className="flex items-center gap-0.5 rounded-full border border-edge bg-sunny px-1.5 text-[11px] font-extrabold text-on-sunny"
          >
            <Trophy size={10} aria-hidden /> {score}
          </span>
        )}
      </div>
    </div>
  );
}

function PersonDesk({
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
  const { peers, excluded: savedExcluded, sending, groups, renames, verified, game } = useBloop();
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
  const [details, setDetails] = useState(false);
  const [asking, setAsking] = useState(false);
  const [fileOver, setFileOver] = useState(false);
  const keys = card.devices.map((d) => d.key);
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

  const glow = fileOver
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
      data-file-over={fileOver || undefined}
      onDragOver={(e) => {
        if (![...e.dataTransfer.types].includes('Files')) return;
        e.preventDefault();
        setFileOver(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFileOver(false);
      }}
      onDrop={(e) => {
        setFileOver(false);
        if (!e.dataTransfer.files.length) return;
        // Marks the drop as handled here, so the window-wide drop doesn't send it again.
        e.preventDefault();
        sendFilesTo([...e.dataTransfer.files], keys);
      }}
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
        <PersonDialog card={card} cards={cards} open={details} onOpenChange={setDetails} />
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
              className="w-28 rounded-lg border border-edge bg-card px-2 py-0.5 text-center text-sm font-bold text-text outline-none"
            />
          ) : (
            <span
              onDoubleClick={() => setEditing(true)}
              title={card.name}
              className="w-max max-w-[9.5rem] truncate rounded-full bg-card px-2 text-sm font-bold leading-tight text-text"
            >
              {card.name}
            </span>
          )}
          <div className="flex items-center gap-1">
            {view && <ConnectionBadge view={view} />}
            {view && <SecurityLock view={view} name={card.name} />}
            {view?.device && verified.includes(view.device.key) && (
              <span
                data-testid="verified"
                title="Verified: you checked the safety code"
                className="grid size-5 place-items-center rounded-full border border-edge bg-lime text-on-lime"
              >
                <ShieldCheck size={11} aria-label="Verified" />
              </span>
            )}
            {score !== undefined && (
              <span
                data-testid="score"
                title="Rounds won in this game"
                className="flex items-center gap-0.5 rounded-full border border-edge bg-sunny px-1.5 text-[11px] font-extrabold text-on-sunny"
              >
                <Trophy size={10} aria-hidden /> {score}
              </span>
            )}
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

/** One device on a desk: tap to pick it, drag it onto another desk to merge or onto the floor to split. */
function DeskDevice({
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
function Fan({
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

/** "Merge into…" button used by the join toast. */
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
          className="z-50 min-w-48 rounded-xl border border-edge bg-card p-1.5 text-text shadow-[var(--elev-lg)]"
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

function OrbMenu({
  card,
  cards,
  onRename,
  onDetails,
  onAsk,
  onShove,
}: {
  card: Card;
  cards: Card[];
  onRename: () => void;
  onDetails: () => void;
  onAsk: () => void;
  onShove: (how: 'closer' | 'back') => void;
}) {
  const { groups } = useBloop();
  const others = cards.filter((c) => c.id !== card.id);
  const item =
    'flex cursor-pointer items-center gap-2 rounded-lg px-3 py-2 outline-none data-[highlighted]:bg-bg2';
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger
        aria-label={`More for ${card.name}`}
        title="Rename or merge"
        className="absolute -right-1 -top-1 grid size-6 place-items-center rounded-full border-2 border-edge bg-card text-text"
      >
        <MoreHorizontal size={14} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          sideOffset={6}
          className="z-50 min-w-48 rounded-xl border border-edge bg-card p-1.5 text-text shadow-[var(--elev-lg)]"
        >
          <DropdownMenu.Item onSelect={onRename} className={item}>
            <Pencil size={14} /> Rename
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={onDetails} className={item}>
            <ShieldCheck size={14} /> Devices and safety…
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={onAsk} className={item}>
            <FileUp size={14} /> Request a file…
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => onShove('closer')} className={item}>
            <ArrowDown size={14} /> Bring closer
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => onShove('back')} className={item}>
            <ArrowUp size={14} /> Move to back
          </DropdownMenu.Item>
          {others.length > 0 && (
            <DropdownMenu.Label className="px-3 pt-2 text-xs font-extrabold text-muted">
              <Combine size={12} className="mr-1 inline" /> Same person as…
            </DropdownMenu.Label>
          )}
          {others.map((c) => (
            <DropdownMenu.Item
              key={c.id}
              onSelect={() => patch({ groups: merge(groups, card, c) })}
              className={item}
            >
              <span
                className="size-4 rounded-full border-2 border-edge"
                style={{ background: c.color }}
              />
              Merge with {c.name}
            </DropdownMenu.Item>
          ))}
          {card.group && (
            <DropdownMenu.Item
              onSelect={() => patch({ groups: split(groups, card.group!.id) })}
              className={item}
            >
              <Split size={14} /> Split into separate devices
            </DropdownMenu.Item>
          )}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

function ConnectionBadge({ view }: { view: PeerView }) {
  const directOnly = useBloop((s) => s.directOnly);
  if (!view.via) return null;
  const direct = view.via !== 'relay';
  return (
    <Popover.Root>
      <Popover.Trigger
        data-testid="via"
        aria-label={`Connection: ${ROUTE_LABEL[view.via]}. Tap for details`}
        className={`inline-flex items-center gap-0.5 whitespace-nowrap rounded-full border-2 border-edge px-1.5 text-[11px] font-extrabold ${direct ? 'bg-lime text-on-lime' : 'bg-cyan text-on-cyan'}`}
      >
        {direct ? <Zap size={11} aria-hidden /> : <Globe size={11} aria-hidden />}
        {ROUTE_LABEL[view.via]}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-testid="via-panel"
          sideOffset={8}
          collisionPadding={12}
          className="z-50 max-h-(--radix-popover-content-available-height) w-72 overflow-y-auto max-w-[calc(100vw-1.5rem)] rounded-xl border border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
        >
          <p className="font-display text-lg">{ROUTE_LABEL[view.via]}</p>
          <p className="text-sm text-muted">{ROUTE_EXPLAIN[view.via]}</p>
          <label className="mt-3 flex items-center gap-2 text-sm font-bold">
            <input
              type="checkbox"
              checked={directOnly}
              onChange={(e) => patch({ directOnly: e.target.checked })}
            />
            Direct only (never use a relay)
          </label>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** The lock on an orb opens what protects the connection, with the four-fruit code to compare. */
function SecurityLock({ view, name }: { view: PeerView; name: string }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        aria-label={`Security with ${name}`}
        title="Security"
        className="grid size-5 place-items-center rounded-full border-2 border-edge bg-card text-text"
      >
        <Lock size={11} />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-testid="security-panel"
          sideOffset={8}
          collisionPadding={12}
          className="z-50 max-h-(--radix-popover-content-available-height) w-72 overflow-y-auto max-w-[calc(100vw-1.5rem)] rounded-xl border border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
        >
          <p className="font-display text-lg">End-to-end encrypted</p>
          <p className="text-sm text-muted">{view.via ? ROUTE_LABEL[view.via] : 'Connecting…'}</p>
          <SecurityBody view={view} name={name} onDone={() => setOpen(false)} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function PendingChip({ peer }: { peer: PeerView }) {
  const now = useNow(2000);
  const directOnly = useBloop((s) => s.directOnly);
  const stuck = peer.stalled || now - peer.since > 20_000;
  return (
    <motion.div
      layout
      initial={{ opacity: 0, scale: 0.6 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.6 }}
      className="flex w-full items-center gap-3 rounded-xl border border-dashed border-violet bg-card p-3 text-text sm:w-80"
    >
      <motion.div
        animate={{ scale: [1, 1.12, 1] }}
        transition={{ duration: 1.6, repeat: Infinity }}
        className="shrink-0"
      >
        <Orb color="var(--c-violet)" size={44} />
      </motion.div>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-bold text-muted">
          {stuck
            ? directOnly
              ? 'No direct path to this device yet, and “Direct only” is on. Try again, or turn it off in Settings.'
              : 'This device isn’t answering. Check that bloop is still open on it, then try again.'
            : peer.state === 'verifying'
              ? 'Checking the room code…'
              : 'Connecting…'}
        </p>
        {stuck && (
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => current.mesh?.retryPeer(peer.id)}
              className="min-h-11 rounded-xl border-2 border-violet px-4 text-sm font-bold text-text"
            >
              Retry
            </button>
            <CopyButton text={() => current.mesh?.report() ?? ''} label="Copy debug info" />
          </div>
        )}
      </div>
    </motion.div>
  );
}
