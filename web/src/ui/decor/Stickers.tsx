import { Minus, Plus, RotateCcw, RotateCw, Trash2 } from 'lucide-react';
import {
  SIZE_DEFAULT,
  STICKERS,
  STICKER_NAMES,
  addSticker,
  removeSticker,
  updateSticker,
  type Decor,
} from '../../lib/decor.ts';
import { StickerArt } from './art.tsx';

/** The decorate panel's stickers: tap one to add it, and size, turn or delete the selected one. */
export function Stickers({
  decor,
  selected,
  onSelect,
  change,
  chip,
}: {
  decor: Decor;
  selected?: string;
  onSelect: (id?: string) => void;
  change: (d: Decor) => void;
  /** The class of the panel's picker buttons. */
  chip: string;
}) {
  const sel = decor.stickers.find((s) => s.id === selected);
  return (
    <>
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
    </>
  );
}
