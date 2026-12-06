import { Suspense, lazy, useEffect, useMemo, useRef, useState } from 'react';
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
  Check,
  Combine,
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
import { markVerified, patch, useBloop, type PeerView } from '../store.ts';
import {
  buildCards,
  deviceName,
  merge,
  rename,
  split,
  type Card,
  type Device,
} from '../lib/people.ts';
import {
  RINGS,
  YOU_SIZE,
  geometry,
  labelWidth,
  nearest,
  place,
  type Geo,
  type Placed,
} from '../lib/scene.ts';
import { Orb, ProgressRing, useNow } from './bits.tsx';
import { SafetyCode } from './Fruit.tsx';
import { current, useDevices } from './hooks.ts';
import { sendFilesTo } from './send.ts';
import { isDefault } from '../lib/decor.ts';
import { ROUTE_EXPLAIN, ROUTE_LABEL } from '../lib/route.ts';

// The decorate editor and the wallpapers are only fetched once someone uses them.
const DecorLayer = lazy(() => import('./decor/Layer.tsx'));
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
    const read = () => setW(Math.round(el.getBoundingClientRect().width));
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [el]);
  return [el, setEl, w] as const;
}

// Moving an orb should only be fooled by an orb under the pointer, never by the orb itself.
const overOthers: CollisionDetection = (args) =>
  pointerWithin({
    ...args,
    droppableContainers: args.droppableContainers.filter((c) => c.id !== args.active?.id),
  });

export function People() {
  const { peers, groups, renames, excluded, layout } = useBloop();
  const devices = useDevices();
  const cards = buildCards(devices, groups, renames);
  const pending = Object.values(peers).filter((p) => p.state !== 'connected' && !p.held);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 8 } }));
  const keys = devices.map((d) => d.key);
  const [scene, sceneRef, width] = useWidth();
  const geo = useMemo(
    () => (width ? geometry(width, cards.length) : undefined),
    [width, cards.length],
  );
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

  const onDragOver = ({ over }: DragOverEvent) => {
    window.clearTimeout(hold.current);
    setArmed(undefined);
    setHover(over ? String(over.id) : undefined);
    if (over) hold.current = window.setTimeout(() => setArmed(String(over.id)), MERGE_HOLD_MS);
  };

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    const wasArmed = armed;
    stopHold();
    setDragging(undefined);
    lastDrag.current = Date.now();
    const from = cards.find((c) => c.id === active.id);
    if (!from || !geo) return;
    const onto = over && over.id === wasArmed ? cards.find((c) => c.id === over.id) : undefined;
    if (onto && onto !== from) {
      patch({ groups: merge(groups, from, onto) });
      return;
    }
    // Otherwise it was a move: save the ring and place it was dropped at.
    const rect = active.rect.current.translated;
    const box = scene?.getBoundingClientRect();
    if (!rect || !box) return;
    const size = Number(active.data.current?.size ?? 64);
    const spot = nearest(geo, rect.left + rect.width / 2 - box.left, rect.top + size / 2 - box.top);
    patch({ layout: { ...layout, [keyOf(from)]: spot } });
  };

  // With nobody left there is nobody to play with: don't leave a finished game waiting for the next arrival.
  const alone = !cards.length;
  useEffect(() => {
    if (alone) patch({ game: undefined, gaming: false });
  }, [alone]);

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
      <p className="-mt-1 text-sm text-muted">
        Tap a person to pick them. Drag closer to you for people you send to most.
        {cards.length > 1 && ' Hold one on another to merge them.'}
      </p>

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
          ref={sceneRef}
          data-testid="scene"
          data-ring-color={look?.ring ?? 'cyan'}
          className="relative isolate w-full select-none rounded-[2rem] border-[3px] border-edge"
          style={{
            height: geo?.H ?? 480,
            background:
              'radial-gradient(120% 90% at 50% 100%, color-mix(in srgb, var(--c-violet) calc(22% * var(--k)), var(--card)), var(--card) 70%)',
            boxShadow: 'var(--elev)',
            ['--ring-color' as string]: `var(--c-${look?.ring ?? 'cyan'})`,
          }}
        >
          {look && (!isDefault(look) || editing) && (
            <Suspense fallback={null}>
              <DecorLayer
                decor={look}
                calm={calm}
                editable={editing}
                selected={stickerId}
                onSelect={setStickerId}
                onChange={(d) => current.mesh?.setDecor(d)}
              />
            </Suspense>
          )}
          {geo && (
            <>
              <Rings geo={geo} />
              <YouOrb geo={geo} />
              <AnimatePresence>
                {cards.map((c) => {
                  const p = placed[c.id];
                  return (
                    p && (
                      <PersonOrb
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
                      />
                    )
                  );
                })}
              </AnimatePresence>
            </>
          )}
        </div>
      </DndContext>

      {(gaming || game) && (
        <Suspense fallback={null}>
          <Games />
        </Suspense>
      )}

      {decorating && (
        <Suspense fallback={null}>
          <DecorEditor
            host={host}
            selected={stickerId}
            onSelect={setStickerId}
            onClose={() => patch({ decorating: false })}
          />
        </Suspense>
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

/** Soft concentric rings of light around you. */
function Rings({ geo }: { geo: Geo }) {
  return (
    <svg
      width={geo.W}
      height={geo.H}
      className="pointer-events-none absolute inset-0 -z-10"
      aria-hidden
    >
      <defs>
        <filter id="ring-glow" x="-10%" y="-10%" width="120%" height="120%">
          <feGaussianBlur stdDeviation="3" />
        </filter>
      </defs>
      {RINGS.map((f, i) => {
        const rx = f * geo.ax;
        const ry = f * geo.ay;
        const d = `M ${geo.cx + rx} ${geo.cy} A ${rx} ${ry} 0 0 0 ${geo.cx - rx} ${geo.cy}`;
        return (
          <g key={f} style={{ color: 'var(--ring-color, var(--c-cyan))' }}>
            <path
              d={d}
              fill="none"
              stroke="currentColor"
              strokeWidth={7}
              opacity={0.18 - i * 0.03}
              filter="url(#ring-glow)"
            />
            <path
              d={d}
              fill="none"
              stroke="currentColor"
              strokeWidth={1.5}
              opacity={0.55 - i * 0.12}
              strokeDasharray={i === 0 ? undefined : '2 7'}
              strokeLinecap="round"
            />
          </g>
        );
      })}
    </svg>
  );
}

function YouOrb({ geo }: { geo: Geo }) {
  const me = useBloop((s) => s.me);
  const score = useBloop((s) =>
    s.game && s.game.phase !== 'invited' && me && s.game.players.includes(me.key)
      ? (s.game.scores[me.key] ?? 0)
      : undefined,
  );
  return (
    <div
      data-testid="you-orb"
      className="absolute flex flex-col items-center gap-0.5"
      style={{ left: geo.cx - 40, top: geo.cy - YOU_SIZE / 2, width: 80 }}
    >
      <Orb color="var(--c-violet)" kind={me?.kind} size={YOU_SIZE} />
      <span className="rounded-full bg-card px-2 text-sm font-extrabold text-text">You</span>
      {score !== undefined && (
        <span
          data-testid="score"
          title="Rounds won in this game"
          className="flex items-center gap-0.5 rounded-full border-2 border-edge bg-sunny px-1.5 text-[11px] font-extrabold text-on-sunny"
        >
          <Trophy size={10} aria-hidden /> {score}
        </span>
      )}
    </div>
  );
}

function PersonOrb({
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
}) {
  const { peers, excluded, sending, groups, renames, verified, game } = useBloop();
  const calm = useReducedMotion();
  // Rounds won in the current game, shown as a small badge on the person's orb.
  const score =
    game && game.phase !== 'invited' && card.devices.some((d) => game.players.includes(d.key))
      ? card.devices.reduce((n, d) => n + (game.scores[d.key] ?? 0), 0)
      : undefined;
  const drag = useDraggable({ id: card.id, data: { size: at.size } });
  const drop = useDroppable({ id: card.id });
  const [editing, setEditing] = useState(false);
  const [fileOver, setFileOver] = useState(false);
  const keys = card.devices.map((d) => d.key);
  const selected = keys.every((k) => !excluded.includes(k));
  const progress = Math.max(0, ...keys.map((k) => sending[k] ?? 0));
  const single = card.devices.length === 1 ? card.devices[0] : undefined;
  const viewOf = (d: Device) => Object.values(peers).find((p) => p.device?.key === d.key);
  const view = viewOf(card.devices[0]);
  const toggle = (on: boolean, which = keys) =>
    patch({
      excluded: on
        ? excluded.filter((k) => !which.includes(k))
        : [...new Set([...excluded, ...which])],
    });
  const lw = labelWidth(geo);
  const ring = at.size + 12;

  const save = (name: string) => {
    setEditing(false);
    if (!name.trim() || name === card.name) return;
    const [g, r] = rename(groups, renames, card, name.trim().slice(0, 40));
    patch({ groups: g, renames: r });
  };

  return (
    <div
      ref={(n) => {
        drag.setNodeRef(n);
        drop.setNodeRef(n);
      }}
      data-testid="person-card"
      data-name={card.name}
      data-key={keyOf(card)}
      data-ring={at.ring}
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
        left: at.x - lw / 2,
        top: at.y - at.size / 2 - 6,
        width: lw,
        zIndex: dragging ? 40 : expanded ? 30 : 10,
        transform: drag.transform
          ? `translate3d(${drag.transform.x}px, ${drag.transform.y}px, 0)`
          : undefined,
        transition: dragging
          ? 'none'
          : 'left 320ms cubic-bezier(.2,.8,.2,1), top 320ms cubic-bezier(.2,.8,.2,1)',
      }}
    >
      <Arrival geo={geo} at={at} color={card.color} skip={!!calm} />
      {progress > 0 && <Beam geo={geo} at={at} color={card.color} />}
      <motion.div
        initial={calm ? false : { x: geo.cx - at.x, y: geo.cy - at.y, scale: 0.3, opacity: 0 }}
        animate={{ x: 0, y: 0, scale: dragging ? 1.12 : fileOver ? 1.25 : 1, opacity: 1 }}
        exit={{ scale: 0.4, opacity: 0 }}
        transition={{ type: 'spring', stiffness: 320, damping: 22 }}
        className="flex flex-col items-center gap-0.5"
      >
        <div className="relative grid place-items-center" style={{ width: ring, height: ring }}>
          {progress > 0 && <ProgressRing value={progress} color="var(--text)" size={ring} />}
          <button
            {...drag.listeners}
            {...drag.attributes}
            aria-pressed={selected}
            aria-label={`${card.name}: ${selected ? 'picked' : 'not picked'}. Tap to ${selected ? 'unpick' : 'pick'}, or drag to move`}
            onClick={() => {
              if (!justDragged()) toggle(!selected);
            }}
            className="relative grid cursor-grab touch-none place-items-center rounded-full outline-offset-4 active:cursor-grabbing"
            style={{
              width: at.size,
              height: at.size,
              opacity: selected ? 1 : 0.55,
              filter: selected ? undefined : 'saturate(0.5)',
              boxShadow: fileOver
                ? `0 0 0 5px var(--card), 0 0 0 8px ${card.color}, 0 0 34px 12px ${card.color}`
                : armed
                  ? `0 0 0 5px var(--text), 0 0 28px 8px ${card.color}`
                  : hovered
                    ? `0 0 0 4px ${card.color}`
                    : selected
                      ? `0 0 0 3px var(--card), 0 0 0 6px ${card.color}, 0 0 22px 4px ${card.color}`
                      : undefined,
              transition: 'box-shadow 150ms, opacity 150ms',
            }}
          >
            <Orb color={card.color} kind={single?.kind} size={at.size} active={progress > 0} />
          </button>
          {selected && (
            <span
              aria-hidden
              className="absolute left-0 top-0 grid size-5 place-items-center rounded-full border-2 border-edge bg-card text-text"
            >
              <Check size={12} strokeWidth={4} />
            </span>
          )}
          {armed && (
            <span className="absolute -top-5 whitespace-nowrap rounded-full bg-text px-2 text-xs font-extrabold text-card">
              Merge
            </span>
          )}
          {!mergeMode && <OrbMenu card={card} cards={cards} onRename={() => setEditing(true)} />}
        </div>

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
            className="w-28 rounded-lg border-2 border-edge bg-card px-2 py-0.5 text-center font-display text-base text-text outline-none"
          />
        ) : (
          <span
            onDoubleClick={() => setEditing(true)}
            title={card.name}
            className="w-max max-w-[9.5rem] truncate rounded-full bg-card px-2 font-display text-base leading-tight text-text"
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
              className="grid size-5 place-items-center rounded-full border-2 border-edge bg-lime text-on-lime"
            >
              <ShieldCheck size={11} aria-label="Verified" />
            </span>
          )}
          {score !== undefined && (
            <span
              data-testid="score"
              title="Rounds won in this game"
              className="flex items-center gap-0.5 rounded-full border-2 border-edge bg-sunny px-1.5 text-[11px] font-extrabold text-on-sunny"
            >
              <Trophy size={10} aria-hidden /> {score}
            </span>
          )}
          {card.group && (
            <button
              onClick={() => setExpanded(!expanded)}
              aria-expanded={expanded}
              aria-label={`${expanded ? 'Hide' : 'Show'} ${card.devices.length} devices of ${card.name}`}
              className="rounded-full border-2 border-edge bg-card px-1.5 text-[11px] font-extrabold text-text"
            >
              {card.devices.length}
            </button>
          )}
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
  const lw = labelWidth(geo);
  const small = 48;
  // Open towards the middle of the scene so the fan never leaves it.
  const down = at.y < 150;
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
      className="absolute left-1/2 m-0 flex list-none items-start gap-2 rounded-3xl border-[3px] border-edge bg-card p-2 shadow-[var(--elev-lg)]"
      style={{
        left: `calc(50% + ${shift}px)`,
        x: '-50%',
        [down ? 'top' : 'bottom']: down ? at.size + 70 : at.size + 40,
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

function OrbMenu({ card, cards, onRename }: { card: Card; cards: Card[]; onRename: () => void }) {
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
          className="z-50 min-w-48 rounded-2xl border-[3px] border-edge bg-card p-1.5 text-text shadow-[var(--elev-lg)]"
        >
          <DropdownMenu.Item onSelect={onRename} className={item}>
            <Pencil size={14} /> Rename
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

/** A beam of light from you to this orb for as long as a transfer to them is running. */
function Beam({ geo, at, color }: { geo: Geo; at: Placed; color: string }) {
  const lw = labelWidth(geo);
  const dx = geo.cx - at.x;
  const dy = geo.cy - at.y;
  return (
    <svg
      data-testid="beam"
      className="pointer-events-none absolute overflow-visible"
      style={{ left: lw / 2, top: at.size / 2 + 6, zIndex: -1 }}
      width={1}
      height={1}
      aria-hidden
    >
      <line
        x1={0}
        y1={0}
        x2={dx}
        y2={dy}
        stroke={color}
        strokeWidth={8}
        opacity={0.25}
        strokeLinecap="round"
      />
      <motion.line
        x1={0}
        y1={0}
        x2={dx}
        y2={dy}
        stroke={color}
        strokeWidth={3}
        strokeLinecap="round"
        strokeDasharray="6 14"
        animate={{ strokeDashoffset: [0, 20] }}
        transition={{ duration: 0.5, repeat: Infinity, ease: 'linear' }}
      />
    </svg>
  );
}

/** A light strand from you to a new arrival, drawn once as they fly in. */
function Arrival({ geo, at, color, skip }: { geo: Geo; at: Placed; color: string; skip: boolean }) {
  const [done, setDone] = useState(skip);
  if (done) return null;
  const dx = geo.cx - at.x;
  const dy = geo.cy - at.y;
  const lw = labelWidth(geo);
  return (
    <svg
      className="pointer-events-none absolute overflow-visible"
      style={{ left: lw / 2, top: at.size / 2 + 6 }}
      width={1}
      height={1}
      aria-hidden
    >
      <motion.path
        d={`M 0 0 Q ${dx * 0.2} ${dy * 0.8} ${dx} ${dy}`}
        fill="none"
        stroke={color}
        strokeWidth={3}
        strokeLinecap="round"
        initial={{ pathLength: 0, opacity: 0.9 }}
        animate={{ pathLength: 1, opacity: [0.9, 0.9, 0] }}
        transition={{ duration: 0.9, ease: 'easeOut' }}
        onAnimationComplete={() => setDone(true)}
      />
    </svg>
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
        className={`inline-flex items-center gap-0.5 rounded-full border-2 border-edge px-1.5 text-[11px] font-extrabold ${direct ? 'bg-lime text-on-lime' : 'bg-cyan text-on-cyan'}`}
      >
        {direct ? <Zap size={11} aria-hidden /> : <Globe size={11} aria-hidden />}
        {ROUTE_LABEL[view.via]}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-testid="via-panel"
          sideOffset={8}
          collisionPadding={12}
          className="z-50 w-72 max-w-[calc(100vw-1.5rem)] rounded-2xl border-[3px] border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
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
  const verified = useBloop((s) => s.verified);
  const changed = useBloop((s) => (view.device ? s.keyChanged[view.device.key] : undefined));
  const [open, setOpen] = useState(false);
  const key = view.device?.key;
  const isVerified = !!key && verified.includes(key);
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
          className="z-50 w-72 max-w-[calc(100vw-1.5rem)] rounded-2xl border-[3px] border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
        >
          <p className="font-display text-lg">End-to-end encrypted</p>
          <p className="text-sm text-muted">
            {view.via ? ROUTE_LABEL[view.via] : 'Connecting…'}
          </p>
          {view.code && (
            <>
              <p className="mt-3 text-sm font-bold">
                Do these four fruits match on {name}’s screen?
              </p>
              <div className="mt-2">
                <SafetyCode code={view.code} size={36} />
              </div>
              {view.number && (
                <p className="mt-2 text-sm text-muted">
                  Or read the number:{' '}
                  <span data-testid="safety-number" className="font-mono font-bold tracking-widest text-text">
                    {view.number}
                  </span>
                </p>
              )}
              {changed ? (
                <div data-testid="key-changed" className="mt-3 rounded-xl border-2 border-edge p-3 text-sm">
                  <p className="font-bold">This device’s key changed since you verified it.</p>
                  <p className="text-muted">
                    bloop is not sending anything to it. If the fruits and number match on its screen, you can trust the new key.
                  </p>
                  <button
                    className="btn tone-lime mt-2"
                    onClick={() => {
                      if (key && view.device) current.mesh?.trust(key, view.device.name);
                      setOpen(false);
                    }}
                  >
                    They match, trust it
                  </button>
                </div>
              ) : isVerified ? (
                <p className="mt-3 flex items-center gap-2 text-sm font-extrabold">
                  <ShieldCheck size={16} /> Verified
                </p>
              ) : (
                <div className="mt-3 flex flex-wrap gap-2">
                  <button
                    className="btn tone-lime"
                    onClick={() => {
                      if (key && view.device) markVerified(key, view.device.name);
                      setOpen(false);
                    }}
                  >
                    They match
                  </button>
                  <button
                    className="btn btn-quiet"
                    onClick={() => {
                      setOpen(false);
                      if (key) current.mesh?.reject(key);
                    }}
                  >
                    They don’t match
                  </button>
                </div>
              )}
            </>
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function PendingChip({ peer }: { peer: PeerView }) {
  const now = useNow(2000);
  const stuck = peer.stalled || now - peer.since > 20_000;
  return (
    <motion.div
      layout
      initial={{ opacity: 0, scale: 0.6 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{ opacity: 0, scale: 0.6 }}
      className="flex w-full items-center gap-3 rounded-3xl border-[3px] border-dashed border-violet bg-card p-3 text-text sm:w-80"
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
            ? 'Can’t reach this device. Your network may be blocking direct connections. Try again, or put one device on a phone hotspot.'
            : peer.state === 'verifying'
              ? 'Checking the room code…'
              : 'Connecting…'}
        </p>
        {stuck && (
          <button
            type="button"
            onClick={() => current.mesh?.retryPeer(peer.id)}
            className="mt-2 min-h-11 rounded-xl border-2 border-violet px-4 text-sm font-bold text-text"
          >
            Retry
          </button>
        )}
      </div>
    </motion.div>
  );
}
