import { useEffect, useRef, useState } from 'react';
import { useBloop } from '../../store.ts';

const RAYS = 14;
const LENGTH = 70;
const LIFE_MS = 1000;

/**
 * Counts files that finish arriving while the room is open. Files already done when the room opened
 * (or when this mounted) don't count, so a reload doesn't replay old arrivals.
 */
export function useArrivals(): number[] {
  const [bursts, setBursts] = useState<number[]>([]);
  const seen = useRef<Set<string> | null>(null);
  const next = useRef(0);
  useEffect(() => {
    const done = (s = useBloop.getState()) => s.inbox.filter((i) => i.file?.status === 'done').map((i) => i.id);
    seen.current = new Set(done());
    return useBloop.subscribe((s) => {
      const fresh = done(s).filter((id) => !seen.current!.has(id));
      if (!fresh.length) return;
      fresh.forEach((id) => seen.current!.add(id));
      const key = ++next.current;
      setBursts((b) => [...b, key]);
      setTimeout(() => setBursts((b) => b.filter((k) => k !== key)), LIFE_MS);
    });
  }, []);
  return bursts;
}

/**
 * The fiber "bloom": a spray of thin light strands in the five strand colours that bursts from
 * `at` (your desk) when a file arrives. Drawn with CSS only (`.bloom`), and not at all with Reduce effects.
 */
export function Bloom({ at, paused }: { at: { x: number; y: number }; paused: boolean }) {
  const bursts = useArrivals();
  if (paused || !bursts.length) return null;
  return (
    <>
      {bursts.map((key) => (
        <g key={key} className="bloom" data-testid="bloom" transform={`translate(${at.x} ${at.y})`}>
          {Array.from({ length: RAYS }, (_, i) => {
            const angle = (i / RAYS) * Math.PI * 2 + (i % 2) * 0.1;
            const len = LENGTH * (0.7 + ((i * 7) % 5) / 12);
            return (
              <line
                key={i}
                x1={0}
                y1={0}
                x2={Math.cos(angle) * len}
                y2={Math.sin(angle) * len}
                stroke={`var(--strand-${(i % 5) + 1})`}
                style={{ color: `var(--strand-${(i % 5) + 1})`, animationDelay: `${(i % 3) * 40}ms` }}
              />
            );
          })}
        </g>
      ))}
    </>
  );
}
