import { useEffect, useState } from 'react';
import { Laptop, Monitor, Smartphone, Tablet } from 'lucide-react';
import type { Kind } from '../lib/env.ts';

export const Logo = ({ size = 44 }: { size?: number }) => <img src="/icon.svg" width={size} height={size} alt="" />;

export function KindIcon({ kind, size = 28 }: { kind: Kind; size?: number }) {
  if (kind === 'iphone' || kind === 'android') return <Smartphone size={size} />;
  if (kind === 'ipad') return <Tablet size={size} />;
  if (kind === 'mac') return <Laptop size={size} />;
  return <Monitor size={size} />;
}

/** Re-renders every `ms` so time-based UI (typing, timeouts) updates. */
export function useNow(ms = 1000) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

export function formatSize(n: number) {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do {
    n /= 1024;
    i++;
  } while (n >= 1024 && i < units.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${units[i]}`;
}

export function ProgressRing({ value, color, size = 76 }: { value: number; color: string; size?: number }) {
  const r = size / 2 - 4;
  const c = 2 * Math.PI * r;
  return (
    <svg width={size} height={size} className="pointer-events-none absolute inset-0 -rotate-90" aria-hidden>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="currentColor" strokeOpacity={0.12} strokeWidth={4} />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke={color}
        strokeWidth={4}
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - Math.min(1, value))}
        style={{ transition: 'stroke-dashoffset 200ms' }}
      />
    </svg>
  );
}
