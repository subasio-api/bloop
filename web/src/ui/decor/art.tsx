import type { ReactNode } from 'react';
import type { StickerKind } from '../../lib/decor.ts';

const INK = '#16133a';
const line = { stroke: INK, strokeWidth: 2.5, strokeLinejoin: 'round', strokeLinecap: 'round' } as const;

/** Original flat stickers, drawn on a 64 by 64 board. Colours are fixed so they read on every wallpaper. */
const ART: Record<StickerKind, ReactNode> = {
  plant: (
    <>
      <path d="M32 40C30 28 20 22 12 22c0 10 8 18 20 18Z" fill="#4ccf6b" {...line} />
      <path d="M32 40C34 24 44 16 54 16c0 12-9 24-22 24Z" fill="#2fb257" {...line} />
      <path d="M20 40h24l-3 18H23Z" fill="#ff7f50" {...line} />
      <path d="M19 40h26v5H19Z" fill="#ff9d76" {...line} />
    </>
  ),
  lamp: (
    <>
      <path d="M20 8h24l8 22H12Z" fill="#ffc83d" {...line} />
      <path d="M32 30v24" {...line} fill="none" />
      <ellipse cx="32" cy="57" rx="12" ry="4" fill="#7c4dff" {...line} />
      <path d="M22 34c4 3 16 3 20 0" stroke="#fff6c8" strokeWidth="2" fill="none" strokeLinecap="round" />
    </>
  ),
  rug: (
    <>
      <ellipse cx="32" cy="34" rx="29" ry="17" fill="#ff5fa2" {...line} />
      <ellipse cx="32" cy="34" rx="20" ry="11" fill="#ffd04d" {...line} />
      <ellipse cx="32" cy="34" rx="10" ry="5.5" fill="#22c7f0" {...line} />
    </>
  ),
  poster: (
    <>
      <rect x="12" y="6" width="40" height="52" rx="3" fill="#fff4dc" {...line} />
      <circle cx="32" cy="24" r="9" fill="#ff6b4a" {...line} />
      <path d="M16 50l10-12 8 8 6-6 8 10Z" fill="#2ee6b8" {...line} />
      <path d="M18 12h28" stroke={INK} strokeWidth="2.5" strokeLinecap="round" />
    </>
  ),
  beanbag: (
    <>
      <path d="M10 52C6 34 18 14 32 14s26 20 22 38c-8 5-36 5-44 0Z" fill="#7c4dff" {...line} />
      <path d="M22 24c4-4 14-4 18 0" stroke="#c9b8ff" strokeWidth="3" fill="none" strokeLinecap="round" />
    </>
  ),
  arcade: (
    <>
      <path d="M14 58V14l6-8h24l6 8v44Z" fill="#3a2f9e" {...line} />
      <rect x="19" y="14" width="26" height="18" rx="2" fill="#0f0c29" {...line} />
      <path d="M24 22h6v6h-6zM36 20h5v5h-5z" fill="#3eebc0" />
      <path d="M17 40h30v6H17Z" fill="#ff5fa2" {...line} />
      <circle cx="26" cy="43" r="2.5" fill="#ffd04d" stroke={INK} strokeWidth="1.5" />
      <circle cx="38" cy="43" r="2.5" fill="#22c7f0" stroke={INK} strokeWidth="1.5" />
    </>
  ),
  disco: (
    <>
      <path d="M32 2v10" {...line} fill="none" />
      <circle cx="32" cy="36" r="22" fill="#c9d4ff" {...line} />
      <path d="M12 28h40M10 38h44M14 48h36M24 15v42M32 14v44M40 15v42" stroke={INK} strokeWidth="1.5" opacity=".55" />
      <path d="M20 24l5-3 3 5-5 3ZM38 40l6-2 1 6-6 2Z" fill="#fff" />
    </>
  ),
  bookshelf: (
    <>
      <rect x="10" y="6" width="44" height="52" rx="3" fill="#b9733a" {...line} />
      <path d="M12 30h40" {...line} fill="none" />
      <path d="M15 12h6v18h-6zM23 16h5v14h-5zM30 10h7v20h-7zM40 14h5v16h-5z" fill="#ff5fa2" {...line} strokeWidth="2" />
      <path d="M15 36h8v18h-8zM25 40h6v14h-6zM34 34h7v20h-7zM43 38h6v16h-6z" fill="#22c7f0" {...line} strokeWidth="2" />
    </>
  ),
  lights: (
    <>
      <path d="M2 10c10 18 20 18 30 6s22-12 30 4" {...line} fill="none" />
      <circle cx="12" cy="24" r="4.5" fill="#ffd04d" {...line} strokeWidth="2" />
      <circle cx="26" cy="28" r="4.5" fill="#ff5fa2" {...line} strokeWidth="2" />
      <circle cx="40" cy="22" r="4.5" fill="#3eebc0" {...line} strokeWidth="2" />
      <circle cx="54" cy="18" r="4.5" fill="#22c7f0" {...line} strokeWidth="2" />
    </>
  ),
  cactus: (
    <>
      <path d="M26 56V18c0-8 12-8 12 0v38Z" fill="#2fb257" {...line} />
      <path d="M26 38h-8c-4 0-4-10 0-10M38 32h8c4 0 4-10 0-10" fill="none" {...line} strokeWidth="5" />
      <path d="M26 38h-8c-4 0-4-10 0-10M38 32h8c4 0 4-10 0-10" fill="none" stroke="#2fb257" strokeWidth="2.2" strokeLinecap="round" />
      <path d="M20 56h24l-2 6H22Z" fill="#ff7f50" {...line} />
      <circle cx="32" cy="12" r="3" fill="#ff5fa2" {...line} strokeWidth="2" />
    </>
  ),
  record: (
    <>
      <rect x="6" y="22" width="52" height="34" rx="4" fill="#b9733a" {...line} />
      <circle cx="28" cy="38" r="13" fill="#16133a" {...line} />
      <circle cx="28" cy="38" r="4.5" fill="#ff5fa2" />
      <path d="M52 24l-12 10" {...line} fill="none" />
      <circle cx="52" cy="24" r="3" fill="#ffd04d" {...line} strokeWidth="2" />
    </>
  ),
  fishtank: (
    <>
      <rect x="6" y="14" width="52" height="38" rx="5" fill="#9fe7ff" {...line} />
      <path d="M8 24h48" stroke="#fff" strokeWidth="2" opacity=".7" />
      <path d="M18 36c6-8 14-8 18 0-4 8-12 8-18 0Z" fill="#ff7f50" {...line} strokeWidth="2" />
      <path d="M18 36l-6-5v10Z" fill="#ff7f50" {...line} strokeWidth="2" />
      <circle cx="31" cy="35" r="1.5" fill={INK} />
      <path d="M46 52V40M42 52c0-6 4-8 4-12" stroke="#2fb257" strokeWidth="3" fill="none" strokeLinecap="round" />
      <rect x="4" y="52" width="56" height="6" rx="2" fill="#7c4dff" {...line} />
    </>
  ),
  neonsign: (
    <>
      <rect x="3" y="14" width="58" height="36" rx="10" fill="#1b1550" stroke="#ff5fa2" strokeWidth="3.5" />
      <text
        x="32"
        y="39"
        textAnchor="middle"
        fontFamily="system-ui, sans-serif"
        fontWeight="800"
        fontSize="19"
        fill="#ffd1e6"
        stroke="#ff5fa2"
        strokeWidth="0.8"
      >
        bloop
      </text>
    </>
  ),
  balloon: (
    <>
      <path d="M32 6c12 0 18 10 16 20-2 9-10 16-16 18-6-2-14-9-16-18C14 16 20 6 32 6Z" fill="#ff5fa2" {...line} />
      <path d="M29 44h6l-3 5Z" fill="#ff5fa2" {...line} strokeWidth="2" />
      <path d="M32 49c-5 4 5 7 0 13" fill="none" {...line} strokeWidth="2" />
      <path d="M22 16c2-4 6-6 9-6" stroke="#fff" strokeWidth="3" fill="none" strokeLinecap="round" opacity=".7" />
    </>
  ),
  pizza: (
    <>
      <path d="M6 24l26-14 26 14v26L32 60 6 50Z" fill="#e8b878" {...line} />
      <path d="M6 24l26 12 26-12M32 36v24" fill="none" {...line} />
      <circle cx="32" cy="22" r="6" fill="#ff6b4a" {...line} strokeWidth="2" />
      <circle cx="44" cy="30" r="3" fill="#ffd04d" {...line} strokeWidth="1.5" />
    </>
  ),
  trophy: (
    <>
      <path d="M18 8h28v14c0 9-6 15-14 15s-14-6-14-15Z" fill="#ffd04d" {...line} />
      <path d="M18 12h-8c0 10 4 14 9 14M46 12h8c0 10-4 14-9 14" fill="none" {...line} />
      <path d="M32 37v10" {...line} fill="none" />
      <path d="M22 47h20l2 11H20Z" fill="#ff9d3d" {...line} />
      <path d="M24 14c0 6 2 10 5 12" stroke="#fff6c8" strokeWidth="2.5" fill="none" strokeLinecap="round" />
    </>
  ),
};

export function StickerArt({ kind }: { kind: StickerKind }) {
  return (
    <svg viewBox="0 0 64 64" width="100%" height="100%" aria-hidden style={{ overflow: 'visible' }}>
      {ART[kind]}
    </svg>
  );
}
