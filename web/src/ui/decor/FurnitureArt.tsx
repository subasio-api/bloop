import type { ReactNode } from 'react';
import { FURNITURE, type FurnKind } from '../../lib/furniture.ts';

const INK = 'rgb(20 18 40 / 0.55)';
const line = { stroke: INK, strokeWidth: 1.5, strokeLinejoin: 'round' } as const;
/** One floor cell is 40 units wide in these drawings; every item is drawn looking straight down. */
const U = 40;

const ART: Record<FurnKind, (w: number, h: number) => ReactNode> = {
  'rug-round': (w, h) => (
    <>
      <ellipse cx={w / 2} cy={h / 2} rx={w / 2 - 2} ry={h / 2 - 2} fill="#7b6cf0" {...line} />
      <ellipse cx={w / 2} cy={h / 2} rx={w / 3} ry={h / 3} fill="#a99bff" {...line} />
      <ellipse cx={w / 2} cy={h / 2} rx={w / 7} ry={h / 7} fill="#5b8cff" {...line} />
    </>
  ),
  'rug-rect': (w, h) => (
    <>
      <rect x="3" y="3" width={w - 6} height={h - 6} rx="10" fill="#e0707f" {...line} />
      <rect x="14" y="14" width={w - 28} height={h - 28} rx="6" fill="#f2b6a0" {...line} />
      <rect x="26" y="26" width={w - 52} height={h - 52} rx="4" fill="#7b6cf0" {...line} />
    </>
  ),
  plant: (w, h) => (
    <>
      <circle cx={w / 2} cy={h / 2} r="15" fill="#c8693d" {...line} />
      <path
        d={`M${w / 2} ${h / 2}m-12 -2c2-12 14-12 12 0c12-2 12 10 0 12c2 12-10 12-12 0c-12 2-12-10 0-12Z`}
        fill="#3fb166"
        {...line}
      />
    </>
  ),
  'tall-plant': (w, h) => (
    <>
      <circle cx={w / 2} cy={h / 2} r="10" fill="#c8693d" {...line} />
      {[0, 60, 120, 180, 240, 300].map((a) => (
        <ellipse
          key={a}
          cx={w / 2}
          cy={h / 2 - 11}
          rx="5"
          ry="13"
          fill="#2f9c58"
          {...line}
          transform={`rotate(${a} ${w / 2} ${h / 2})`}
        />
      ))}
    </>
  ),
  lamp: (w, h) => (
    <>
      <circle cx={w / 2} cy={h / 2} r="16" fill="#ffe08a" fillOpacity="0.45" />
      <circle cx={w / 2} cy={h / 2} r="9" fill="#ffd04d" {...line} />
      <circle cx={w / 2} cy={h / 2} r="3" fill="#fff6c8" />
    </>
  ),
  bookshelf: (w, h) => (
    <>
      <rect x="2" y="6" width={w - 4} height={h - 12} rx="3" fill="#a8693a" {...line} />
      {Array.from({ length: Math.floor((w - 10) / 7) }, (_, i) => (
        <rect key={i} x={6 + i * 7} y="10" width="5" height={h - 20} fill={['#e0707f', '#5b8cff', '#f4c44d', '#3fb166'][i % 4]} />
      ))}
    </>
  ),
  couch: (w, h) => (
    <>
      <rect x="2" y="4" width={w - 4} height={h - 8} rx="9" fill="#5b8cff" {...line} />
      <rect x="2" y="4" width={w - 4} height="10" rx="5" fill="#3f6fe0" {...line} />
      <rect x="6" y="15" width={(w - 16) / 3} height={h - 24} rx="5" fill="#7ba3ff" {...line} />
      <rect x={6 + (w - 16) / 3 + 2} y="15" width={(w - 16) / 3} height={h - 24} rx="5" fill="#7ba3ff" {...line} />
      <rect x={6 + 2 * ((w - 16) / 3 + 2)} y="15" width={(w - 16) / 3} height={h - 24} rx="5" fill="#7ba3ff" {...line} />
    </>
  ),
  beanbag: (w, h) => (
    <>
      <ellipse cx={w / 2} cy={h / 2} rx="16" ry="15" fill="#f08a4b" {...line} />
      <ellipse cx={w / 2 - 4} cy={h / 2 - 4} rx="7" ry="5" fill="#f7b27f" />
    </>
  ),
  'coffee-table': (w, h) => (
    <>
      <rect x="4" y="8" width={w - 8} height={h - 16} rx="7" fill="#b9814f" {...line} />
      <circle cx={w / 2 - 8} cy={h / 2} r="5" fill="#fff" {...line} />
      <rect x={w / 2 + 3} y={h / 2 - 5} width="12" height="10" rx="2" fill="#e0707f" {...line} />
    </>
  ),
  whiteboard: (w, h) => (
    <>
      <rect x="2" y="8" width={w - 4} height={h - 16} rx="2" fill="#fff" {...line} />
      <path d={`M10 ${h / 2 - 3}h${w * 0.4}M10 ${h / 2 + 4}h${w * 0.55}`} stroke="#5b8cff" strokeWidth="2" strokeLinecap="round" />
    </>
  ),
  poster: (w, h) => (
    <>
      <rect x="9" y="6" width={w - 18} height={h - 12} rx="2" fill="#fff4dc" {...line} />
      <circle cx={w / 2} cy={h / 2 - 3} r="6" fill="#e0707f" />
      <path d={`M13 ${h - 10}l8-8 6 6 5-4 5 6Z`} fill="#3fb166" />
    </>
  ),
  arcade: (w, h) => (
    <>
      <rect x="6" y="4" width={w - 12} height={h - 8} rx="5" fill="#3a2f9e" {...line} />
      <rect x="10" y="8" width={w - 20} height="10" rx="2" fill="#0f0c29" />
      <rect x="10" y={h - 18} width={w - 20} height="9" rx="2" fill="#e0707f" {...line} />
      <circle cx="16" cy={h - 13.5} r="2.5" fill="#ffd04d" />
      <circle cx={w - 16} cy={h - 13.5} r="2.5" fill="#3eebc0" />
    </>
  ),
  fishtank: (w, h) => (
    <>
      <rect x="2" y="6" width={w - 4} height={h - 12} rx="4" fill="#8fd9ff" {...line} />
      <rect x="6" y="10" width={w - 12} height={h - 20} rx="2" fill="#bdeaff" />
      <ellipse cx={w * 0.4} cy={h / 2} rx="6" ry="3.5" fill="#f08a4b" />
      <ellipse cx={w * 0.7} cy={h / 2 + 5} rx="5" ry="3" fill="#f4c44d" />
    </>
  ),
  record: (w, h) => (
    <>
      <rect x="4" y="4" width={w - 8} height={h - 8} rx="4" fill="#a8693a" {...line} />
      <circle cx={w / 2} cy={h / 2} r="13" fill="#16133a" {...line} />
      <circle cx={w / 2} cy={h / 2} r="4" fill="#e0707f" />
      <path d={`M${w - 8} 9L${w / 2 + 6} ${h / 2 - 5}`} stroke={INK} strokeWidth="2" strokeLinecap="round" />
    </>
  ),
  'game-table': (w, h) => (
    <>
      <rect x="4" y="4" width={w - 8} height={h - 8} rx="9" fill="#1f8a5b" {...line} />
      <rect x="9" y="9" width={w - 18} height={h - 18} rx="6" fill="#2fb67a" />
      <circle cx={w * 0.38} cy={h * 0.45} r="6" fill="#fff" {...line} />
      <circle cx={w * 0.62} cy={h * 0.58} r="6" fill="#e0707f" {...line} />
    </>
  ),
};

/** The drawing for one item; its box is the item's unturned footprint. */
export function FurnitureArt({ kind }: { kind: FurnKind }) {
  const { w, h } = FURNITURE[kind];
  return (
    <svg
      viewBox={`0 0 ${w * U} ${h * U}`}
      width="100%"
      height="100%"
      preserveAspectRatio="none"
      aria-hidden
      style={{ overflow: 'visible' }}
    >
      {ART[kind](w * U, h * U)}
    </svg>
  );
}
