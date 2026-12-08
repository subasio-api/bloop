// Small shared pieces. The first screen loads this file, so nothing here may import `motion`.
import { useEffect, useState } from 'react';
import { Moon, Sun } from 'lucide-react';
import { useTheme } from '../lib/theme.ts';

/** The brand: the word "bloop" set in type. No logo art. */
export function Wordmark({ className = 'text-2xl' }: { className?: string }) {
  return (
    <span className={`wordmark ${className}`} data-testid="wordmark">
      bloop
    </span>
  );
}

/** Sun/moon switch. The choice is saved and applied before first paint. */
export function ThemeToggle({ className = '' }: { className?: string }) {
  const [theme, toggle] = useTheme();
  const dark = theme === 'dark';
  return (
    <button
      onClick={toggle}
      aria-label={dark ? 'Switch to light mode' : 'Switch to dark mode'}
      aria-pressed={dark}
      data-testid="theme-toggle"
      className={`btn btn-quiet !p-3 ${className}`}
    >
      <span key={theme} className="spin-in grid">
        {dark ? <Moon size={20} /> : <Sun size={20} />}
      </span>
    </button>
  );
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

/** Ring drawn around an orb while a file is going to that device. */
export function ProgressRing({
  value,
  color,
  size = 76,
}: {
  value: number;
  color: string;
  size?: number;
}) {
  const r = size / 2 - 3;
  const c = 2 * Math.PI * r;
  return (
    <svg
      width={size}
      height={size}
      className="pointer-events-none absolute inset-0 -rotate-90"
      aria-hidden
    >
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke="var(--text)"
        strokeOpacity={0.15}
        strokeWidth={5}
      />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke={color}
        strokeWidth={5}
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - Math.min(1, value))}
        style={{ transition: 'stroke-dashoffset 200ms' }}
      />
    </svg>
  );
}
