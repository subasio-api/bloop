import { useEffect, useRef } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import { useBloop } from '../store.ts';
import { Bloom } from './room/Bloom.tsx';
import { usePageVisible } from '../platform/visible.ts';
import { Strand } from './room/Strand.tsx';
import type { Kind } from '../platform/device.ts';
import { WALL_ROWS, type Geo, type Placed } from '../lib/scene.ts';

/** Floor, walls, a window and a door. Pure decoration: it never catches a tap. */
export function Floor({ geo, floor = 'wood' }: { geo: Geo; floor?: string }) {
  const wall = geo.cell * WALL_ROWS;
  return (
    <div aria-hidden data-testid="floor" data-floor={floor} className="room-floor pointer-events-none absolute inset-0 -z-10">
      <div className="room-wall absolute inset-x-0 top-0" style={{ height: wall }}>
        <div
          className="room-window absolute"
          style={{
            left: '50%',
            top: wall * 0.2,
            width: Math.min(geo.cell * 3, geo.W * 0.3),
            height: wall * 0.6,
            transform: 'translateX(-50%)',
          }}
        />
        <div
          className="room-door absolute"
          style={{ left: geo.cell * 0.4, top: wall * 0.12, width: geo.cell * 1, height: wall * 0.88 }}
        />
      </div>
      <div className="room-shade absolute inset-0" />
    </div>
  );
}

const centre = (p: Placed) => ({ x: p.x + p.w / 2, y: p.y + p.h * 0.35 });

/**
 * The cables from your desk to everyone else's: one component draws them all, so later upgrades
 * (line styles, tiers) have a single place to live. A busy cable shows moving light.
 */
export function Cables({
  geo,
  you,
  desks,
}: {
  geo: Geo;
  you: Placed;
  desks: { id: string; at: Placed; color: string; busy: boolean }[];
}) {
  const a = centre(you);
  const visible = usePageVisible();
  // Reduce effects (or the OS setting) leaves the strands as still colour.
  const reduce = useBloop((s) => s.reduceDecor);
  const osCalm = useReducedMotion();
  const calm = reduce || !!osCalm;
  const svg = useRef<SVGSVGElement>(null);
  useEffect(() => {
    // The gradients' colour shift runs on the SVG clock; CSS pauses the tips (`data-paused`).
    if (visible && !calm) svg.current?.unpauseAnimations();
    else svg.current?.pauseAnimations();
  }, [visible, calm, desks.length]);
  return (
    <svg
      ref={svg}
      data-testid="cables"
      data-paused={!visible}
      width={geo.W}
      height={geo.H}
      className="pointer-events-none absolute inset-0 z-[1]"
      aria-hidden
    >
      {desks.map((d, i) => {
        const b = centre(d.at);
        const mx = (a.x + b.x) / 2;
        const path = `M ${a.x} ${a.y} Q ${mx} ${Math.max(a.y, b.y) + geo.cell * 0.4} ${b.x} ${b.y}`;
        return (
          <g key={d.id} data-testid={d.busy ? 'beam' : 'cable'}>
            <Strand path={path} from={a} to={b} seed={i} paused={!visible} />
            {d.busy && (
              <motion.path
                d={path}
                fill="none"
                stroke={d.color}
                strokeWidth={4}
                strokeLinecap="round"
                strokeDasharray="6 14"
                animate={{ strokeDashoffset: [0, 20] }}
                transition={{ duration: 0.5, repeat: Infinity, ease: 'linear' }}
              />
            )}
          </g>
        );
      })}
      <Bloom at={a} paused={!visible || calm} />
    </svg>
  );
}

/** A device seen from above, with its connection light (green direct, blue relay, grey connecting). */
export function DeskItem({
  kind,
  light,
  size = 36,
}: {
  kind: Kind;
  light: 'direct' | 'relay' | 'none';
  size?: number;
}) {
  const body = 'var(--device-body)';
  const edge = 'var(--device-edge)';
  const lamp = light === 'direct' ? 'var(--c-lime)' : light === 'relay' ? 'var(--c-cyan)' : 'var(--edge)';
  return (
    <svg width={size} height={size * 0.8} viewBox="0 0 40 32" aria-hidden className="overflow-visible">
      {(kind === 'iphone' || kind === 'android') && (
        <rect x="13" y="2" width="14" height="28" rx="3.5" fill={body} stroke={edge} strokeWidth="1.5" />
      )}
      {kind === 'ipad' && (
        <rect x="6" y="3" width="28" height="26" rx="4" fill={body} stroke={edge} strokeWidth="1.5" />
      )}
      {kind === 'mac' && (
        <>
          <rect x="7" y="2" width="26" height="16" rx="2" fill={body} stroke={edge} strokeWidth="1.5" />
          <rect x="4" y="20" width="32" height="10" rx="2" fill={body} stroke={edge} strokeWidth="1.5" />
        </>
      )}
      {(kind === 'windows' || kind === 'linux' || kind === 'other') && (
        <>
          <rect x="4" y="3" width="32" height="18" rx="2" fill={body} stroke={edge} strokeWidth="1.5" />
          <rect x="15" y="24" width="10" height="5" rx="1.5" fill={body} stroke={edge} strokeWidth="1.5" />
        </>
      )}
      <circle cx="35" cy="5" r="3.2" fill={lamp} stroke="var(--card)" strokeWidth="1.2" />
    </svg>
  );
}

/** A person from above: round head, shoulders, in their colour. No face. */
export function Avatar({ color, size }: { color: string; size: number }) {
  return (
    <span className="relative block" style={{ width: size, height: size }} aria-hidden>
      <span
        className="absolute bottom-0 left-1/2 block -translate-x-1/2 rounded-[999px]"
        style={{
          width: size,
          height: size * 0.62,
          background: `color-mix(in srgb, ${color} 78%, #000)`,
        }}
      />
      <span
        className="absolute left-1/2 block -translate-x-1/2 rounded-full"
        style={{
          width: size * 0.56,
          height: size * 0.56,
          top: size * 0.12,
          background: color,
          boxShadow: '0 0 0 2px color-mix(in srgb, var(--outline) 25%, transparent)',
        }}
      />
    </span>
  );
}
