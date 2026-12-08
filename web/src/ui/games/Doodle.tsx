import { useEffect, useRef, useState } from 'react';
import { Eraser, Trash2 } from 'lucide-react';
import { DOODLE_COLORS, type Stroke } from '../../lib/games.ts';
import type { Game } from '../../lib/gameCtl.ts';
import { current } from '../hooks.ts';

const COLOR_NAMES = ['black', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink', 'eraser'];
const PAPER = '#ffffff';

function drawStroke(ctx: CanvasRenderingContext2D, s: Stroke, W: number, H: number) {
  ctx.strokeStyle = s.c === 'erase' ? PAPER : s.c;
  ctx.fillStyle = ctx.strokeStyle;
  ctx.lineWidth = s.w * W * (s.c === 'erase' ? 3 : 1);
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  if (s.p.length === 1) {
    ctx.beginPath();
    ctx.arc(s.p[0][0] * W, s.p[0][1] * H, ctx.lineWidth / 2, 0, Math.PI * 2);
    ctx.fill();
    return;
  }
  ctx.beginPath();
  s.p.forEach(([x, y], i) => (i ? ctx.lineTo(x * W, y * H) : ctx.moveTo(x * W, y * H)));
  ctx.stroke();
}

export function Doodle({ game }: { game: Game }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const live = useRef<Stroke | undefined>(undefined);
  const [color, setColor] = useState<(typeof DOODLE_COLORS)[number]>(DOODLE_COLORS[0]);
  const ring = (on: boolean) => (on ? '0 0 0 3px var(--card), 0 0 0 5px var(--text)' : undefined);

  const redraw = () => {
    const cv = ref.current;
    const ctx = cv?.getContext('2d');
    if (!cv || !ctx) return;
    ctx.fillStyle = PAPER;
    ctx.fillRect(0, 0, cv.width, cv.height);
    for (const s of game.strokes) drawStroke(ctx, s, cv.width, cv.height);
    if (live.current) drawStroke(ctx, live.current, cv.width, cv.height);
  };
  useEffect(redraw, [game.strokes]);

  const at = (e: React.PointerEvent): [number, number] => {
    const r = ref.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };

  return (
    <>
      <canvas
        ref={ref}
        data-testid="doodle-canvas"
        data-strokes={game.strokes.length}
        aria-label="Shared drawing board"
        width={800}
        height={520}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          live.current = { id: crypto.randomUUID(), c: color, w: 0.008, p: [at(e)] };
          redraw();
        }}
        onPointerMove={(e) => {
          if (!live.current || live.current.p.length >= 1500) return;
          live.current.p.push(at(e));
          redraw();
        }}
        onPointerUp={() => {
          const s = live.current;
          live.current = undefined;
          if (s) current.mesh?.games.doodleStroke(s);
        }}
        onPointerCancel={() => {
          live.current = undefined;
          redraw();
        }}
        className="aspect-[800/520] w-full touch-none rounded-xl border border-edge bg-white"
        style={{ cursor: 'crosshair' }}
      />
      <div className="flex flex-wrap items-center gap-2">
        {DOODLE_COLORS.map((c, i) =>
          c === 'erase' ? (
            <button
              key={c}
              aria-pressed={color === c}
              aria-label="Colour: eraser"
              title="Eraser"
              onClick={() => setColor(c)}
              className="grid size-8 place-items-center rounded-full border border-edge bg-card text-text"
              style={{ boxShadow: ring(color === c) }}
            >
              <Eraser size={14} />
            </button>
          ) : (
            <button
              key={c}
              aria-pressed={color === c}
              aria-label={`Colour: ${COLOR_NAMES[i]}`}
              title={COLOR_NAMES[i]}
              onClick={() => setColor(c)}
              className="size-8 rounded-full border border-edge"
              style={{ background: c, boxShadow: ring(color === c) }}
            />
          ),
        )}
        <button
          className="btn btn-quiet ml-auto !py-1"
          onClick={() => current.mesh?.games.doodleClear()}
        >
          <Trash2 size={16} /> Clear board
        </button>
      </div>
    </>
  );
}
