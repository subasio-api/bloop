import { useState } from 'react';
import { DESK_COLS, DESK_ROWS, type Geo, type Spot } from '../../lib/scene.ts';
import { FURNITURE, clampItem, fits, sizeOf, type Furn } from '../../lib/furniture.ts';
import { FurnitureArt } from './FurnitureArt.tsx';

/** Desk boxes in cells, for checking that furniture doesn't land on a desk. */
export const deskBoxes = (spots: Spot[]) =>
  spots.map((s) => ({ c: s.c, r: s.r, w: DESK_COLS, h: DESK_ROWS }));

/**
 * The furniture on the floor. It sits under the desks and cables and ignores the pointer, so it
 * never blocks a tap. While the host is decorating, items can be picked and dragged (snapping to
 * the grid, never onto a desk or another solid item).
 */
export default function Furniture({
  geo,
  items,
  desks,
  editable,
  selected,
  onSelect,
  onChange,
  onPlay,
}: {
  geo: Geo;
  items: Furn[];
  desks: Spot[];
  editable: boolean;
  selected?: string;
  onSelect?: (id?: string) => void;
  onChange?: (items: Furn[]) => void;
  /** Tapping the game table (outside Decorate mode) opens the games. */
  onPlay?: () => void;
}) {
  const [drag, setDrag] = useState<{ id: string; c: number; r: number }>();
  const boxes = deskBoxes(desks);

  const start = (e: React.PointerEvent, f: Furn) => {
    if (!editable) return;
    e.preventDefault();
    onSelect?.(f.id);
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const from = { x: e.clientX, y: e.clientY };
    let last = { c: f.c, r: f.r };
    const move = (ev: PointerEvent) => {
      last = {
        c: f.c + Math.round((ev.clientX - from.x) / geo.cell),
        r: f.r + Math.round((ev.clientY - from.y) / geo.cell),
      };
      setDrag({ id: f.id, ...last });
    };
    const end = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', end);
      el.removeEventListener('pointercancel', end);
      setDrag(undefined);
      if (ev.type === 'pointercancel') return;
      const next = { ...f, ...last };
      if ((last.c !== f.c || last.r !== f.r) && fits(geo, next, items, boxes))
        onChange?.(items.map((i) => (i.id === f.id ? next : i)));
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', end);
  };

  return (
    <div
      data-testid="furniture"
      className="absolute inset-0"
      style={{ pointerEvents: 'none', zIndex: 0 }}
      onPointerDown={(e) => {
        if (editable && e.target === e.currentTarget) onSelect?.(undefined);
      }}
    >
      {items.map((raw) => {
        const f = clampItem(geo, drag?.id === raw.id ? { ...raw, c: drag.c, r: drag.r } : raw);
        const base = FURNITURE[f.k];
        const { w, h } = sizeOf(f);
        // The art is drawn unturned and spun about its centre, so a quarter turn fills the swapped box.
        const left = (f.c + w / 2 - base.w / 2) * geo.cell;
        const top = (f.r + h / 2 - base.h / 2) * geo.cell;
        const moving = drag?.id === f.id;
        const blocked = moving && !fits(geo, f, items, boxes);
        const playable = !editable && f.k === 'game-table' && !!onPlay;
        return (
          <div
            key={f.id}
            data-testid="furn"
            data-kind={f.k}
            data-id={f.id}
            data-c={f.c}
            data-r={f.r}
            data-turn={f.t}
            data-flat={'flat' in base}
            className={`furn ${editable ? 'cursor-grab active:cursor-grabbing' : ''}`}
            onPointerDown={(e) => start(e, f)}
            {...(playable
              ? {
                  role: 'button',
                  tabIndex: 0,
                  'aria-label': 'Game table: open games',
                  onClick: onPlay,
                  onKeyDown: (e: React.KeyboardEvent) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onPlay?.();
                    }
                  },
                }
              : {})}
            style={{
              left,
              top,
              width: base.w * geo.cell,
              height: base.h * geo.cell,
              transform: `rotate(${f.t * 90}deg)`,
              pointerEvents: editable || playable ? 'auto' : 'none',
              cursor: playable ? 'pointer' : undefined,
              touchAction: editable ? 'none' : undefined,
              opacity: blocked ? 0.45 : 1,
              outline: editable && selected === f.id ? '2px dashed var(--c-violet)' : undefined,
              outlineOffset: 3,
              borderRadius: 8,
            }}
          >
            <FurnitureArt kind={f.k} />
          </div>
        );
      })}
    </div>
  );
}
