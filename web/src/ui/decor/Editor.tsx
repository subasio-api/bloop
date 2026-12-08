import { Minus, Plus, RotateCcw, RotateCw, Trash2 } from 'lucide-react';
import {
  RING_COLORS,
  SIZE_DEFAULT,
  STICKERS,
  STICKER_NAMES,
  WALLPAPERS,
  WALLPAPER_NAMES,
  addSticker,
  removeSticker,
  updateSticker,
  type Decor,
} from '../../lib/decor.ts';
import {
  FLOORS,
  FLOOR_NAMES,
  FURNITURE,
  FURN_KINDS,
  MAX_ITEMS,
  clampItem,
  fits,
  freeSpotFor,
  starterItems,
  type Furn,
  type FurnKind,
} from '../../lib/furniture.ts';
import type { Geo, Spot } from '../../lib/scene.ts';
import { patch, useBloop } from '../../store.ts';
import { deskBoxes } from './Furniture.tsx';
import { FurnitureArt } from './FurnitureArt.tsx';
import { current } from '../hooks.ts';
import { StickerArt } from './art.tsx';
import './decor.css';

/**
 * The decorate panel. Everything the host picks is applied to the room at once and sent to
 * everyone; guests only get the "Reduce decorations" switch, because the room's look is the host's.
 */
export default function Editor({
  host,
  selected,
  onSelect,
  onClose,
  geo,
  desks,
}: {
  geo?: Geo;
  desks: Spot[];
  host: boolean;
  selected?: string;
  onSelect: (id?: string) => void;
  onClose: () => void;
}) {
  const { decor, reduceDecor } = useBloop();
  const change = (d: Decor) => current.mesh?.messages.setDecor(d);
  const sel = decor.stickers.find((s) => s.id === selected);
  const items = geo ? (decor.items ?? starterItems(geo)) : [];
  const furn = items.find((f) => f.id === selected);
  const setItems = (next: Furn[]) => change({ ...decor, items: next });
  const addFurn = (k: FurnKind) => {
    if (!geo || items.length >= MAX_ITEMS) return;
    const spot = freeSpotFor(geo, { id: crypto.randomUUID(), k, c: Math.floor(geo.cols / 2), r: 2, t: 0 }, items, deskBoxes(desks));
    if (!spot) return;
    setItems([...items, spot]);
    onSelect(spot.id);
  };
  const reduceBox = (
    <label className="flex items-center gap-2 text-sm font-bold">
      <input
        type="checkbox"
        checked={reduceDecor}
        onChange={(e) => patch({ reduceDecor: e.target.checked })}
        className="size-4 accent-[var(--c-violet)]"
      />
      Reduce decorations
    </label>
  );
  const chip =
    'rounded-xl border-2 border-edge bg-card p-1 text-text outline-offset-2 hover:bg-bg2';

  if (!host)
    return (
      <div
        data-testid="decor-panel"
        className="surface flex flex-wrap items-center gap-3 border border-edge p-3"
      >
        <p className="text-sm text-muted">The person who made the room sets how it looks.</p>
        {reduceBox}
        <button onClick={onClose} className="btn btn-quiet ml-auto !py-1">
          Done
        </button>
      </div>
    );

  return (
    <div
      data-testid="decor-panel"
      role="group"
      aria-label="Decorate the room"
      className="surface flex max-h-[45vh] flex-col gap-3 overflow-y-auto border border-edge p-3 sm:p-4"
    >
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="font-display text-xl">Decorate</h2>
        {reduceBox}
        <button onClick={onClose} className="btn tone-violet ml-auto !py-1">
          Done
        </button>
      </div>

      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-1 text-xs font-extrabold uppercase tracking-widest text-muted">
          Floor
        </legend>
        <div className="flex flex-wrap gap-2">
          {FLOORS.map((f) => (
            <button
              key={f}
              aria-pressed={decor.floor === f}
              aria-label={`Floor: ${FLOOR_NAMES[f]}`}
              onClick={() => change({ ...decor, floor: f })}
              className={`${chip} min-h-11 px-3 text-sm font-bold`}
              style={{
                borderColor: decor.floor === f ? 'var(--c-violet)' : undefined,
                background:
                  decor.floor === f
                    ? 'color-mix(in srgb, var(--c-violet) 18%, var(--card))'
                    : undefined,
              }}
            >
              {FLOOR_NAMES[f]}
            </button>
          ))}
        </div>
      </fieldset>

      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-1 text-xs font-extrabold uppercase tracking-widest text-muted">
          Furniture: tap to add, drag it in the room
        </legend>
        <div className="flex flex-wrap gap-2">
          {FURN_KINDS.map((k) => (
            <button
              key={k}
              aria-label={`Place ${FURNITURE[k].name}`}
              title={FURNITURE[k].name}
              onClick={() => addFurn(k)}
              className={`${chip} flex w-[4.5rem] flex-col items-center gap-0.5 text-[11px] font-bold`}
            >
              <span className="block size-10">
                <FurnitureArt kind={k} />
              </span>
              <span className="w-full truncate text-center">{FURNITURE[k].name}</span>
            </button>
          ))}
        </div>
        {furn && geo && (
          <div className="mt-2 flex flex-wrap items-center gap-2" data-testid="furn-tools">
            <span className="text-sm font-bold">{FURNITURE[furn.k].name}</span>
            {!('wall' in FURNITURE[furn.k]) && (
              <button
                className="btn btn-quiet !px-2 !py-1"
                aria-label="Rotate furniture"
                title="Rotate"
                onClick={() => {
                  const next = clampItem(geo, { ...furn, t: furn.t + 1 });
                  if (fits(geo, next, items, deskBoxes(desks)))
                    setItems(items.map((i) => (i.id === furn.id ? next : i)));
                }}
              >
                <RotateCw size={16} /> Rotate
              </button>
            )}
            <button
              className="btn btn-quiet ml-auto !py-1"
              aria-label="Delete furniture"
              onClick={() => {
                setItems(items.filter((i) => i.id !== furn.id));
                onSelect(undefined);
              }}
            >
              <Trash2 size={16} /> Delete
            </button>
          </div>
        )}
      </fieldset>

      <details data-testid="decor-extras">
        <summary className="min-h-11 cursor-pointer select-none py-2 text-sm font-bold text-muted">
          More: wallpaper, ring colour, stickers
        </summary>
        <div className="flex flex-col gap-3">
      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-1 text-xs font-extrabold uppercase tracking-widest text-muted">
          Wallpaper
        </legend>
        <div className="flex flex-wrap gap-2">
          {WALLPAPERS.map((w) => (
            <button
              key={w}
              aria-pressed={decor.wall === w}
              aria-label={`Wallpaper: ${WALLPAPER_NAMES[w]}`}
              title={WALLPAPER_NAMES[w]}
              onClick={() => change({ ...decor, wall: w })}
              className={`${chip} flex w-[4.5rem] flex-col items-center gap-1 text-[11px] font-bold`}
              style={{
                borderColor: decor.wall === w ? 'var(--c-violet)' : undefined,
                background:
                  decor.wall === w
                    ? 'color-mix(in srgb, var(--c-violet) 18%, var(--card))'
                    : undefined,
              }}
            >
              <span className="relative block h-9 w-full overflow-hidden rounded-lg border-2 border-edge bg-bg2">
                {w !== 'none' && <span className={`wall wall-${w} decor-calm !rounded-none`} />}
              </span>
              <span className="w-full truncate text-center">{WALLPAPER_NAMES[w]}</span>
            </button>
          ))}
        </div>
      </fieldset>

      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-1 text-xs font-extrabold uppercase tracking-widest text-muted">
          Ring colour
        </legend>
        <div className="flex flex-wrap gap-2">
          {RING_COLORS.map((c) => (
            <button
              key={c}
              aria-pressed={decor.ring === c}
              aria-label={`Ring colour: ${c}`}
              title={c}
              onClick={() => change({ ...decor, ring: c })}
              className="size-8 rounded-full border border-edge"
              style={{
                background: `var(--c-${c})`,
                boxShadow:
                  decor.ring === c ? '0 0 0 3px var(--card), 0 0 0 5px var(--text)' : undefined,
              }}
            />
          ))}
        </div>
      </fieldset>

      <fieldset className="m-0 border-0 p-0">
        <legend className="mb-1 text-xs font-extrabold uppercase tracking-widest text-muted">
          Stickers: tap to add, then drag it in the room
        </legend>
        <div className="flex flex-wrap gap-2">
          {STICKERS.map((k) => (
            <button
              key={k}
              aria-label={`Add ${STICKER_NAMES[k]}`}
              title={STICKER_NAMES[k]}
              onClick={() => {
                const id = crypto.randomUUID();
                change(addSticker(decor, k, id));
                onSelect(id);
              }}
              className={`${chip} size-12`}
            >
              <StickerArt kind={k} />
            </button>
          ))}
        </div>
      </fieldset>

      {sel && (
        <div
          className="flex flex-wrap items-center gap-2 border-t-2 border-line pt-3"
          data-testid="sticker-tools"
        >
          <span className="text-sm font-bold">{STICKER_NAMES[sel.k]}</span>
          <button
            className="btn btn-quiet !px-2 !py-1"
            aria-label="Smaller"
            title="Smaller"
            onClick={() => change(updateSticker(decor, sel.id, { s: sel.s * 0.85 }))}
          >
            <Minus size={16} />
          </button>
          <button
            className="btn btn-quiet !px-2 !py-1"
            aria-label="Bigger"
            title="Bigger"
            onClick={() => change(updateSticker(decor, sel.id, { s: sel.s / 0.85 }))}
          >
            <Plus size={16} />
          </button>
          <button
            className="btn btn-quiet !px-2 !py-1"
            aria-label="Turn left"
            title="Turn left"
            onClick={() => change(updateSticker(decor, sel.id, { r: sel.r - 15 }))}
          >
            <RotateCcw size={16} />
          </button>
          <button
            className="btn btn-quiet !px-2 !py-1"
            aria-label="Turn right"
            title="Turn right"
            onClick={() => change(updateSticker(decor, sel.id, { r: sel.r + 15 }))}
          >
            <RotateCw size={16} />
          </button>
          <button
            className="btn btn-quiet !px-2 !py-1"
            aria-label="Reset size and turn"
            title="Reset size and turn"
            onClick={() => change(updateSticker(decor, sel.id, { s: SIZE_DEFAULT, r: 0 }))}
          >
            Reset
          </button>
          <button
            className="btn btn-quiet ml-auto !py-1"
            aria-label="Delete sticker"
            onClick={() => {
              change(removeSticker(decor, sel.id));
              onSelect(undefined);
            }}
          >
            <Trash2 size={16} /> Delete
          </button>
        </div>
      )}
        </div>
      </details>
    </div>
  );
}
