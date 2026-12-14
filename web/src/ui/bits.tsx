// Small shared pieces. The first screen loads this file, so nothing here may import `motion`.
import { useEffect, useState } from 'react';
import { Moon, Sun } from 'lucide-react';
import { useTheme } from '../lib/theme.ts';

/** The brand: the word "bloop" set in type. No logo art. */
export function Wordmark({ className = 'text-2xl' }: { className?: string }) {
  return (
    <span className={`wordmark ${className}`} data-testid="wordmark" data-text="bloop">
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
