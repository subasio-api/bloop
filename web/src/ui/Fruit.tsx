import type { ReactNode } from 'react';
import { COLOURS, FRUITS, type FruitToken } from '../lib/fruit.ts';

// Original flat fruit drawings on a 48x48 grid. The body takes the token's colour; stems and
// leaves are fixed so the shape stays recognisable in every colour.
const COLOUR_HEX: Record<(typeof COLOURS)[number], string> = {
  Red: '#e5484d',
  Orange: '#f7852b',
  Yellow: '#f5c518',
  Green: '#4cb944',
  Teal: '#14b8a6',
  Blue: '#3b82f6',
  Purple: '#8b5cf6',
  Pink: '#ec4899',
};
const INK = '#16133a';
const LEAF = '#3f9a3a';
const STEM = '#7a4b2a';

const leaf = (d: string) => <path d={d} fill={LEAF} stroke={INK} strokeWidth="1.5" strokeLinejoin="round" />;
const stem = (d: string) => <path d={d} fill="none" stroke={STEM} strokeWidth="2.5" strokeLinecap="round" />;
const dots = (pts: [number, number][], r = 1.3, fill = INK) =>
  pts.map(([x, y]) => <circle key={`${x}-${y}`} cx={x} cy={y} r={r} fill={fill} opacity="0.55" />);
const berryCluster = (pts: [number, number][], c: string, r = 6) =>
  pts.map(([x, y]) => <circle key={`${x}-${y}`} cx={x} cy={y} r={r} fill={c} stroke={INK} strokeWidth="1.5" />);
const round = (c: string, cx = 24, cy = 27, rx = 15, ry = 15) => (
  <ellipse cx={cx} cy={cy} rx={rx} ry={ry} fill={c} stroke={INK} strokeWidth="2" />
);

export const DRAW: Record<(typeof FRUITS)[number], (c: string) => ReactNode> = {
  Apple: (c) => (<>{round(c, 24, 28, 16, 15)}{stem('M24 14c0-3 1-5 3-7')}{leaf('M26 11c4-4 9-3 10-2-1 4-6 6-10 2z')}</>),
  Pear: (c) => (<><path d="M24 11c5 0 7 6 8 11 6 3 8 8 6 12-3 6-9 6-14 6s-11 0-14-6c-2-4 0-9 6-12 1-5 3-11 8-11z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{stem('M24 11c0-3 1-5 2-6')}{leaf('M26 8c3-3 8-2 9-1-1 4-6 5-9 1z')}</>),
  Cherry: (c) => (<>{stem('M16 30c1-10 6-18 15-22M32 31c-1-9-2-16-1-23')}{leaf('M31 9c4-3 9-1 10 1-2 4-7 4-10-1z')}{berryCluster([[15, 34], [32, 35]], c, 8)}</>),
  Banana: (c) => (<><path d="M9 14c2 14 10 25 30 26 3 0 4-3 1-4C26 33 19 26 17 12z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{stem('M9 14l1-5')}</>),
  Grape: (c) => (<>{berryCluster([[16, 21], [24, 21], [32, 21], [20, 29], [28, 29], [24, 37]], c, 6)}{stem('M24 15v-6')}{leaf('M25 10c3-4 9-3 11-1-2 4-8 5-11 1z')}</>),
  Lemon: (c) => (<><path d="M5 24c0-4 4-6 7-6 3-5 9-8 14-8s9 3 10 8c3 0 6 2 7 6 0 4-3 6-7 6-3 5-9 8-14 8s-9-3-10-8c-4 0-7-2-7-6z" transform="matrix(.9 0 0 .9 2.4 2.4)" fill={c} stroke={INK} strokeWidth="2.2" strokeLinejoin="round" />{leaf('M30 11c3-3 7-3 9-2-1 4-6 5-9 2z')}</>),
  Orange: (c) => (<>{round(c, 24, 27, 16, 16)}{dots([[18, 22], [28, 20], [32, 29], [22, 32], [15, 30], [26, 26]])}{leaf('M24 12c3-4 9-4 11-2-2 4-8 6-11 2z')}</>),
  Strawberry: (c) => (<><path d="M24 43C10 36 7 24 9 18c3-4 10-5 15-3 5-2 12-1 15 3 2 6-1 18-15 25z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{dots([[17, 23], [24, 22], [31, 23], [20, 30], [28, 30], [24, 37]], 1.4, '#fff')}{leaf('M24 16l-9-5 5-1 4-4 4 4 5 1z')}</>),
  Watermelon: (c) => (<><path d="M5 18h38c0 14-9 24-19 24S5 32 5 18z" fill={LEAF} stroke={INK} strokeWidth="2" strokeLinejoin="round" /><path d="M9 18h30c0 10-7 18-15 18S9 28 9 18z" fill={c} />{dots([[17, 23], [24, 27], [31, 23]], 1.6)}</>),
  Pineapple: (c) => (<><ellipse cx="24" cy="30" rx="12" ry="14" fill={c} stroke={INK} strokeWidth="2" /><path d="M15 24l18 14M33 24L15 38M24 18v24" stroke={INK} strokeWidth="1.2" opacity="0.4" />{leaf('M24 17c-6-2-8-8-8-11 4 1 7 4 8 8 1-4 4-8 8-9 0 3-2 9-8 12z')}</>),
  Kiwi: (c) => (<><ellipse cx="24" cy="25" rx="17" ry="14" fill={STEM} stroke={INK} strokeWidth="2" /><ellipse cx="24" cy="25" rx="14" ry="11" fill={c} /><ellipse cx="24" cy="25" rx="4" ry="3" fill="#f6f3da" />{dots([[17, 22], [31, 22], [18, 29], [30, 29], [24, 17], [24, 33]], 1.2)}</>),
  Peach: (c) => (<><path d="M24 12c9-2 17 5 17 15 0 9-8 15-17 15S7 36 7 27c0-10 8-17 17-15z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" /><path d="M24 13c-3 8-3 18 1 27" fill="none" stroke={INK} strokeWidth="1.5" opacity="0.4" />{leaf('M25 12c3-5 9-6 12-4-1 5-8 8-12 4z')}</>),
  Plum: (c) => (<>{round(c, 24, 28, 15, 14)}<path d="M24 15c-2 8-2 18 1 26" fill="none" stroke={INK} strokeWidth="1.4" opacity="0.35" />{stem('M24 15c0-3 1-5 3-7')}{leaf('M26 11c4-3 8-2 10 0-2 4-7 5-10 0z')}</>),
  Coconut: (c) => (<><circle cx="24" cy="25" r="16" fill={STEM} stroke={INK} strokeWidth="2" /><path d="M10 25a14 14 0 0 1 28 0z" fill={c} opacity="0.9" />{dots([[19, 29], [29, 29], [24, 34]], 2.2)}</>),
  Mango: (c) => (<><path d="M10 28C9 15 20 8 30 11c10 3 12 15 6 24-6 8-24 8-26-7z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{leaf('M28 10c2-4 8-5 11-3-1 5-8 7-11 3z')}</>),
  Blueberry: (c) => (<><circle cx="24" cy="26" r="16" fill={c} stroke={INK} strokeWidth="2" /><path d="M24 20l4 3-1 5h-6l-1-5z" fill="none" stroke={INK} strokeWidth="2" strokeLinejoin="round" opacity="0.6" /></>),
  Lime: (c) => (<><ellipse cx="24" cy="26" rx="16" ry="13" fill={c} stroke={INK} strokeWidth="2" /><path d="M10 26c0-6 6-11 14-11" fill="none" stroke="#fff" strokeWidth="3" strokeLinecap="round" opacity="0.5" />{leaf('M25 13c3-4 8-4 10-2-2 4-7 5-10 2z')}</>),
  Fig: (c) => (<><path d="M24 10c4 0 5 4 7 9 6 4 9 8 7 13-2 6-8 9-14 9s-12-3-14-9c-2-5 1-9 7-13 2-5 3-9 7-9z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{stem('M24 10V5')}</>),
  Pomegranate: (c) => (<>{round(c, 24, 28, 16, 15)}<path d="M17 14l3 5h8l3-5-4 2-3-4-3 4z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />{dots([[18, 28], [26, 26], [30, 33], [21, 35]], 1.6, '#fff')}</>),
  Raspberry: (c) => (<>{berryCluster([[17, 22], [24, 20], [31, 22], [20, 29], [28, 29], [24, 36], [16, 32], [32, 32]], c, 5.5)}{leaf('M24 15l-7-6 6 1 1-5 1 5 6-1z')}</>),
  Apricot: (c) => (<><ellipse cx="24" cy="27" rx="16" ry="14" fill={c} stroke={INK} strokeWidth="2" /><path d="M24 14c-2 9-2 17 0 27" fill="none" stroke={INK} strokeWidth="1.4" opacity="0.35" />{leaf('M25 13c3-4 8-4 10-2-2 4-7 5-10 2z')}</>),
  Papaya: (c) => (<><path d="M24 6c11 0 16 12 14 24-2 9-7 14-14 14S10 39 10 30C8 18 13 6 24 6z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" /><ellipse cx="24" cy="29" rx="5" ry="9" fill="#2b2420" opacity="0.8" />{dots([[24, 24], [24, 29], [24, 34]], 1.2, '#fff')}</>),
  Avocado: (c) => (<><path d="M24 5c6 0 8 8 10 14 5 4 7 8 6 13-2 7-8 11-16 11S10 39 8 32c-1-5 1-9 6-13 2-6 4-14 10-14z" fill={LEAF} stroke={INK} strokeWidth="2" strokeLinejoin="round" /><path d="M24 11c4 0 6 7 7 12 4 3 5 6 4 9-1 5-5 8-11 8s-10-3-11-8c-1-3 0-6 4-9 1-5 3-12 7-12z" fill={c} opacity="0.55" /><circle cx="24" cy="33" r="6" fill={STEM} stroke={INK} strokeWidth="1.5" /></>),
  Melon: (c) => (<><circle cx="24" cy="26" r="16" fill={c} stroke={INK} strokeWidth="2" /><path d="M24 10c-6 6-6 26 0 32M24 10c6 6 6 26 0 32M9 22c10 4 20 4 30 0M9 32c10-4 20-4 30 0" fill="none" stroke={INK} strokeWidth="1.2" opacity="0.35" />{stem('M24 10V5')}</>),
  Dragonfruit: (c) => (<><ellipse cx="24" cy="27" rx="13" ry="16" fill={c} stroke={INK} strokeWidth="2" />{leaf('M11 22L3 18l8-2zM37 22l8-4-8-2zM12 33l-8 3 9 1zM36 33l8 3-9 1zM24 11l-3-8 6 0z')}</>),
  Lychee: (c) => (<><circle cx="24" cy="27" r="15" fill={c} stroke={INK} strokeWidth="2" />{dots([[16, 22], [24, 20], [32, 22], [14, 30], [22, 28], [30, 29], [18, 37], [27, 37], [35, 36]], 1.1)}{stem('M24 12V6')}{leaf('M25 9c3-3 7-3 9-1-2 4-6 4-9 1z')}</>),
  Passionfruit: (c) => (<><circle cx="24" cy="26" r="16" fill={c} stroke={INK} strokeWidth="2" /><path d="M10 25a14 14 0 0 1 28 0z" fill="#ffd966" /><path d="M10 25h28" stroke={INK} strokeWidth="2" /><circle cx="20" cy="21" r="2" fill={INK} opacity="0.6" /><circle cx="28" cy="20" r="2" fill={INK} opacity="0.6" /></>),
  Starfruit: (c) => (<path d="M24 4l6 12 13 2-9 9 2 13-12-6-12 6 2-13-9-9 13-2z" fill={c} stroke={INK} strokeWidth="2" strokeLinejoin="round" />),
  Persimmon: (c) => (<>{round(c, 24, 29, 16, 13)}<path d="M13 18l11 4 11-4-4-3-7 2-7-2z" fill={LEAF} stroke={INK} strokeWidth="1.5" strokeLinejoin="round" />{stem('M24 17V9')}</>),
  Blackberry: (c) => (<>{berryCluster([[17, 21], [24, 19], [31, 21], [15, 29], [22, 28], [29, 28], [34, 30], [19, 36], [27, 36]], c, 5.2)}{leaf('M24 14l-7-6 6 1 1-5 1 5 6-1z')}</>),
  Cranberry: (c) => (<>{berryCluster([[17, 29], [31, 29], [24, 18]], c, 8)}{leaf('M24 10c3-3 7-3 9-1-2 4-6 4-9 1z')}</>),
  Guava: (c) => (<><path d="M24 8c9 0 15 7 15 16 0 11-7 19-15 19S9 35 9 24C9 15 15 8 24 8z" fill={c} stroke={INK} strokeWidth="2" /><ellipse cx="24" cy="25" rx="8" ry="10" fill="#ffd1dc" opacity="0.7" />{dots([[22, 22], [27, 24], [22, 29], [27, 30]], 1.1)}{leaf('M26 9c3-4 8-4 10-2-2 4-7 5-10 2z')}</>),
};

export function FruitIcon({ token, size = 40 }: { token: FruitToken; size?: number }) {
  return (
    <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden>
      {DRAW[token.fruit](COLOUR_HEX[token.colour])}
    </svg>
  );
}

/** The four-fruit safety code. Labels under each fruit work for colour-blind users and reading aloud. */
export function SafetyCode({ code, size = 40 }: { code: FruitToken[]; size?: number }) {
  return (
    <ul data-testid="safety-code" className="m-0 flex list-none flex-wrap gap-2 p-0" aria-label="Safety code">
      {code.map((t, i) => (
        <li key={i} className="flex w-16 flex-col items-center gap-0.5 text-center">
          <FruitIcon token={t} size={size} />
          <span className="text-[11px] font-bold leading-tight">{t.label}</span>
        </li>
      ))}
    </ul>
  );
}
