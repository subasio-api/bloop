import { useRef, useState } from 'react';
import {
  PointerSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
} from '@dnd-kit/core';
import { patch, useBloop } from '../../store.ts';
import { merge, moveDevice, splitOut, type Card } from '../../lib/people.ts';
import { backSpot, closerSpot, nearestFree, snap, type Geo, type Placed } from '../../lib/scene.ts';
import { DEVICE_PREFIX, isDevice, keyOf } from './ids.ts';

/** A merge target needs the pointer to rest on it this long, so moving past an orb never merges. */
const MERGE_HOLD_MS = 400;

// Moving an orb should only be fooled by an orb under the pointer, never by the orb itself.
const overOthers: CollisionDetection = (args) =>
  pointerWithin({
    ...args,
    droppableContainers: args.droppableContainers.filter((c) => c.id !== args.active?.id),
  });

/** Dragging desks and devices around the room: move, merge, split, and the menu's shoves. */
export function useDeskDrag(
  cards: Card[],
  placed: Record<string, Placed>,
  geo: Geo | undefined,
  scene: HTMLDivElement | null,
) {
  const groups = useBloop((s) => s.groups);
  const layout = useBloop((s) => s.layout);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 8 } }));
  const [dragging, setDragging] = useState<string>();
  const [hover, setHover] = useState<string>();
  const [armed, setArmed] = useState<string>();
  const hold = useRef<number>(undefined);
  const lastDrag = useRef(0);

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

  /** Every desk except this one, plus your own. */
  const takenBesides = (g: Geo, cardId: string) => [
    g.you,
    ...Object.entries(placed)
      .filter(([id]) => id !== cardId)
      .map(([, p]) => p),
  ];

  /** "Bring closer" / "Move to back": the desk goes to the nearest free spot there. */
  const shove = (card: Card, how: 'closer' | 'back') => {
    if (!geo || !placed[card.id]) return;
    const from = placed[card.id];
    const others = takenBesides(geo, card.id);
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
    const spot = nearestFree(geo, want, takenBesides(geo, from.id)) ?? was;
    patch({ layout: { ...layout, [keyOf(from)]: { c: spot.c, r: spot.r } } });
  };

  return {
    dragging,
    hover,
    armed,
    justDragged: () => Date.now() - lastDrag.current < 250,
    shove,
    dnd: {
      sensors,
      collisionDetection: overOthers,
      onDragStart: ({ active }: { active: { id: string | number } }) =>
        setDragging(String(active.id)),
      onDragOver,
      onDragEnd,
      onDragCancel: () => {
        stopHold();
        setDragging(undefined);
      },
    },
  };
}
