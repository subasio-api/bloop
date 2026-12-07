import { useRef } from 'react';
import { updateSticker, type Decor } from '../../lib/decor.ts';
import { StickerArt } from './art.tsx';
import './decor.css';

/**
 * The wallpaper and stickers behind the orbs. It sits under everything in the scene, and only
 * takes pointer input while the host is decorating (orbs are still on top and keep their taps).
 */
export default function Layer({
  decor,
  calm,
  editable,
  selected,
  onSelect,
  onChange,
}: {
  decor: Decor;
  /** Reduce decorations: a still wallpaper and no stickers. */
  calm: boolean;
  editable: boolean;
  selected?: string;
  onSelect?: (id?: string) => void;
  onChange?: (d: Decor) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const showStickers = editable || !calm;

  const startDrag = (e: React.PointerEvent, id: string) => {
    if (!editable || !box.current) return;
    e.preventDefault();
    onSelect?.(id);
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const rect = box.current.getBoundingClientRect();
    const start = decor.stickers.find((s) => s.id === id)!;
    const from = { x: e.clientX, y: e.clientY };
    let latest = decor;
    const move = (ev: PointerEvent) => {
      latest = updateSticker(decor, id, {
        x: start.x + (ev.clientX - from.x) / rect.width,
        y: start.y + (ev.clientY - from.y) / rect.height,
      });
      onChange?.(latest);
    };
    const end = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', end);
      el.removeEventListener('pointercancel', end);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', end);
  };

  return (
    <div
      ref={box}
      aria-hidden={!editable}
      data-testid="decor"
      className="absolute inset-0 z-[1]"
      style={{ pointerEvents: 'none' }}
      onPointerDown={(e) => {
        if (editable && e.target === e.currentTarget) onSelect?.(undefined);
      }}
    >
      <div
        data-testid="decor-wall"
        data-wall={decor.wall}
        // Wallpapers belonged to the old ring scene; the top-down room has a real floor instead.
        // The choice is still kept (and synced) but not painted over the floor.
        className={`wall wall-${decor.wall} ${calm ? 'decor-calm' : ''} hidden`}
        style={{ zIndex: -1 }}
      />
      {showStickers &&
        decor.stickers.map((s) => (
          <div
            key={s.id}
            data-testid="sticker"
            data-kind={s.k}
            data-id={s.id}
            data-x={s.x.toFixed(3)}
            data-y={s.y.toFixed(3)}
            data-size={s.s.toFixed(3)}
            data-rot={Math.round(s.r)}
            onPointerDown={(e) => startDrag(e, s.id)}
            className={`sticker-handle absolute ${editable ? 'cursor-grab active:cursor-grabbing' : ''}`}
            style={{
              left: `${s.x * 100}%`,
              top: `${s.y * 100}%`,
              width: `${s.s * 100}%`,
              aspectRatio: '1',
              minWidth: 28,
              transform: `translate(-50%, -50%) rotate(${s.r}deg)`,
              pointerEvents: editable ? 'auto' : 'none',
              outline: editable && selected === s.id ? '2px dashed var(--c-violet)' : undefined,
              outlineOffset: 4,
              borderRadius: 8,
              filter: 'drop-shadow(0 3px 0 rgb(0 0 0 / 0.18))',
            }}
          >
            <StickerArt kind={s.k} />
          </div>
        ))}
    </div>
  );
}
