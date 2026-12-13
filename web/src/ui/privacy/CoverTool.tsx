import { useEffect, useRef, useState } from 'react';
import type { Box } from '../../privacy/cover.ts';
import { fitBox } from '../../privacy/cover.ts';
import { flattenImage, renamed } from '../../privacy/flatten.ts';
import { sendFilesTo } from '../send.ts';

type Mode = 'cover' | 'crop';

/** Choose a picture, drag boxes to cover with solid blocks or to crop, and send a new flattened PNG. */
export function CoverTool({ keys }: { keys: string[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [bitmap, setBitmap] = useState<ImageBitmap>();
  const [name, setName] = useState('');
  const [mode, setMode] = useState<Mode>('cover');
  const [covers, setCovers] = useState<Box[]>([]);
  const [crop, setCrop] = useState<Box>();
  const [drag, setDrag] = useState<Box>();
  const [busy, setBusy] = useState(false);

  const choose = async (file: File | undefined) => {
    setCovers([]);
    setCrop(undefined);
    if (!file) return setBitmap(undefined);
    try {
      setBitmap(await createImageBitmap(file));
      setName(file.name);
    } catch {
      setBitmap(undefined);
    }
  };

  // Draws the picture, solid blocks over the covers, and a dashed frame for the crop.
  useEffect(() => {
    const c = canvas.current;
    const ctx = c?.getContext('2d');
    if (!c || !ctx || !bitmap) return;
    c.width = bitmap.width;
    c.height = bitmap.height;
    ctx.drawImage(bitmap, 0, 0);
    ctx.fillStyle = '#000';
    for (const b of [...covers, ...(drag && mode === 'cover' ? [drag] : [])]) ctx.fillRect(b.x, b.y, b.w, b.h);
    const frame = drag && mode === 'crop' ? drag : crop;
    if (frame) {
      ctx.lineWidth = Math.max(2, bitmap.width / 300);
      ctx.strokeStyle = '#fff';
      ctx.setLineDash([ctx.lineWidth * 4, ctx.lineWidth * 3]);
      ctx.strokeRect(frame.x, frame.y, frame.w, frame.h);
    }
  }, [bitmap, covers, crop, drag, mode]);

  const at = (e: React.PointerEvent) => {
    const r = canvas.current!.getBoundingClientRect();
    return { x: ((e.clientX - r.left) / r.width) * bitmap!.width, y: ((e.clientY - r.top) / r.height) * bitmap!.height };
  };
  const start = useRef<{ x: number; y: number } | undefined>(undefined);
  // The box being drawn, kept here too: moves render lazily, so a release can come before the last one shows.
  const live = useRef<Box | undefined>(undefined);
  const moveTo = (b: Box | undefined) => {
    live.current = b;
    setDrag(b);
  };
  const finish = () => {    const box = live.current && bitmap && fitBox(live.current, bitmap.width, bitmap.height);
    if (box && box.w > 2 && box.h > 2) {
      if (mode === 'cover') setCovers((c) => [...c, box]);
      else setCrop(box);
    }
    start.current = undefined;
    moveTo(undefined);
  };

  const send = async () => {
    if (!bitmap) return;
    setBusy(true);
    try {
      const blob = await flattenImage(bitmap, covers, crop);
      if (blob) sendFilesTo([new File([blob], renamed(name, 'edited', '.png'), { type: 'image/png' })], keys);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3">
      <label className="block text-sm font-bold text-muted" htmlFor="cover-file">
        Choose a picture
      </label>
      <input
        id="cover-file"
        data-testid="cover-input"
        type="file"
        accept="image/*"
        onChange={(e) => void choose(e.target.files?.[0])}
      />
      {bitmap && (
        <>
          <div className="flex flex-wrap items-center gap-2" role="group" aria-label="What dragging does">
            {(['cover', 'crop'] as const).map((m) => (
              <button
                key={m}
                aria-pressed={mode === m}
                className={`btn ${mode === m ? 'tone-violet' : 'btn-quiet'}`}
                onClick={() => setMode(m)}
              >
                {m === 'cover' ? 'Cover with a block' : 'Crop'}
              </button>
            ))}
            <button
              className="btn btn-quiet"
              disabled={!covers.length && !crop}
              onClick={() => (crop && mode === 'crop' ? setCrop(undefined) : setCovers((c) => c.slice(0, -1)))}
            >
              Undo
            </button>
          </div>
          <canvas
            ref={canvas}
            data-testid="cover-canvas"
            aria-label="The picture. Drag to draw a box."
            // The box is exactly the picture (no letterbox), so a pointer maps straight to a pixel.
            style={{
              width: `min(100%, ${(50 * bitmap.width) / bitmap.height}vh)`,
              aspectRatio: `${bitmap.width} / ${bitmap.height}`,
            }}
            className="mx-auto block cursor-crosshair touch-none rounded-lg border border-edge"
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              start.current = at(e);
              moveTo({ ...start.current, w: 0, h: 0 });
            }}
            onPointerMove={(e) => {
              if (!start.current) return;
              const p = at(e);
              moveTo({ x: start.current.x, y: start.current.y, w: p.x - start.current.x, h: p.y - start.current.y });
            }}
            onPointerUp={finish}
            onPointerCancel={() => {
              start.current = undefined;
              moveTo(undefined);
            }}
          />
          <p className="text-sm text-muted">
            Blocks are solid, not blurred, so nothing under them can be brought back. The result is a new picture with
            no camera details; the original is not changed.
          </p>
        </>
      )}
      <button
        className="btn tone-pink"
        disabled={!bitmap || busy || (!covers.length && !crop) || !keys.length}
        title={keys.length ? 'Send the edited picture' : 'Pick someone first'}
        onClick={() => void send()}
      >
        Send edited picture
      </button>
    </div>
  );
}
