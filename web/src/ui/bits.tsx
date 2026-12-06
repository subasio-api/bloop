import { useEffect, useState } from 'react';
import { motion } from 'motion/react';
import { Laptop, Monitor, Moon, Smartphone, Sun, Tablet } from 'lucide-react';
import type { Kind } from '../lib/env.ts';
import { useTheme } from '../lib/theme.ts';

export const Logo = ({ size = 44 }: { size?: number }) => (
  <img src="/icon.svg" width={size} height={size} alt="" />
);

export function KindIcon({ kind, size = 28 }: { kind: Kind; size?: number }) {
  if (kind === 'iphone' || kind === 'android') return <Smartphone size={size} />;
  if (kind === 'ipad') return <Tablet size={size} />;
  if (kind === 'mac') return <Laptop size={size} />;
  return <Monitor size={size} />;
}

const BLOBS = [
  'M50 6c24 0 42 16 42 42 0 28-16 46-42 46S8 76 8 48C8 22 26 6 50 6z',
  'M52 5c26 2 41 20 40 44-1 27-17 45-43 45C23 94 8 74 9 49 10 24 28 3 52 5z',
  'M48 7c25-3 44 14 44 40 0 29-18 47-43 47S6 74 8 47C10 24 26 10 48 7z',
];

/** The original round "bloop" mascot: a blob in the device's colour, with eyes and a device badge. */
export function Blob({
  color,
  kind,
  size = 72,
  active = false,
  seed = 0,
}: {
  color: string;
  kind?: Kind;
  size?: number;
  active?: boolean;
  seed?: number;
}) {
  return (
    <motion.div
      className="relative shrink-0"
      style={{ width: size, height: size }}
      whileHover={{ rotate: [0, -8, 8, -4, 0], scale: 1.06, transition: { duration: 0.45 } }}
      animate={
        active ? { rotate: [0, -10, 10, -8, 8, 0], scale: [1, 1.1, 1] } : { rotate: 0, scale: 1 }
      }
      transition={
        active
          ? { duration: 0.8, repeat: Infinity }
          : { type: 'spring', stiffness: 400, damping: 18 }
      }
    >
      <svg viewBox="0 0 100 100" width={size} height={size} aria-hidden>
        <path
          d={BLOBS[seed % BLOBS.length]}
          fill={color}
          stroke="var(--outline)"
          strokeWidth="3.5"
          strokeLinejoin="round"
        />
        <path
          d="M22 28c6-10 16-14 26-14"
          fill="none"
          stroke="#fff"
          strokeOpacity="0.55"
          strokeWidth="5"
          strokeLinecap="round"
        />
        <ellipse cx="37" cy="46" rx="9" ry="11" fill="#fff" stroke="#16133a" strokeWidth="2.5" />
        <ellipse cx="63" cy="46" rx="9" ry="11" fill="#fff" stroke="#16133a" strokeWidth="2.5" />
        <circle cx="39" cy="49" r="4.5" fill="#16133a" />
        <circle cx="65" cy="49" r="4.5" fill="#16133a" />
        <path
          d="M40 68c6 6 14 6 20 0"
          fill="none"
          stroke="#16133a"
          strokeWidth="3.5"
          strokeLinecap="round"
        />
      </svg>
      {kind && (
        <span
          className="absolute -bottom-1 -right-1 grid place-items-center rounded-full border-2 bg-card text-text"
          style={{ width: size * 0.42, height: size * 0.42, borderColor: 'var(--outline)' }}
        >
          <KindIcon kind={kind} size={size * 0.24} />
        </span>
      )}
    </motion.div>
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
      className={`btn btn-quiet !p-2.5 ${className}`}
    >
      <motion.span
        key={theme}
        initial={{ rotate: -90, scale: 0.4, opacity: 0 }}
        animate={{ rotate: 0, scale: 1, opacity: 1 }}
        transition={{ type: 'spring', stiffness: 500, damping: 20 }}
        className="grid"
      >
        {dark ? <Moon size={20} /> : <Sun size={20} />}
      </motion.span>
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

/** Ring drawn around a blob while a file is going to that device. */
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

/** Three bouncing dots for "typing…". */
export function TypingDots() {
  return (
    <span className="inline-flex items-end gap-0.5" aria-hidden>
      {[0, 1, 2].map((i) => (
        <motion.span
          key={i}
          className="size-1.5 rounded-full bg-violet"
          animate={{ y: [0, -4, 0] }}
          transition={{ duration: 0.6, repeat: Infinity, delay: i * 0.12 }}
        />
      ))}
    </span>
  );
}
