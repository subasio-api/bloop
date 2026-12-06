import { useEffect, useId, useState } from 'react';
import { motion } from 'motion/react';
import { Laptop, Monitor, Moon, Smartphone, Sun, Tablet, Volume2, VolumeX } from 'lucide-react';
import type { Kind } from '../lib/env.ts';
import { useTheme } from '../lib/theme.ts';
import { onSoundChange, setSound, soundOn } from '../lib/sound.ts';

// Fiber-optic strands: soft curves that converge into one bright dot. Shared by the mark, the orbs
// and (as a static copy) public/icon.svg.
const STRANDS = [
  'M2 10C20 10 28 26 44 32',
  'M2 22C18 22 28 30 44 32',
  'M2 42C18 42 28 34 44 32',
  'M2 54C20 54 28 38 44 32',
  'M2 32C16 32 30 32 44 32',
];

/** The Bloop mark: glowing light strands that converge into a bright dot. */
export function LogoMark({ size = 44 }: { size?: number }) {
  const id = useId();
  return (
    <svg viewBox="0 0 64 64" width={size} height={size} aria-hidden>
      <defs>
        <linearGradient id={`${id}s`} x1="0" x2="1">
          <stop offset="0" stopColor="#7c4dff" stopOpacity="0.2" />
          <stop offset="0.6" stopColor="#22c7f0" />
          <stop offset="1" stopColor="#2ee6b8" />
        </linearGradient>
        <radialGradient id={`${id}d`}>
          <stop offset="0" stopColor="#fff" />
          <stop offset="0.45" stopColor="#bff6ff" />
          <stop offset="1" stopColor="#22c7f0" stopOpacity="0" />
        </radialGradient>
      </defs>
      <g fill="none" stroke={`url(#${id}s)`} strokeWidth="3" strokeLinecap="round">
        {STRANDS.map((d) => (
          <path key={d} d={d} />
        ))}
      </g>
      <circle cx="46" cy="32" r="15" fill={`url(#${id}d)`} />
      <circle cx="46" cy="32" r="6.5" fill="#fff" />
    </svg>
  );
}

/** The mark on its own; screens that need the word set it next to this. */
export const Logo = LogoMark;

export function KindIcon({ kind, size = 28 }: { kind: Kind; size?: number }) {
  if (kind === 'iphone' || kind === 'android') return <Smartphone size={size} />;
  if (kind === 'ipad') return <Tablet size={size} />;
  if (kind === 'mac') return <Laptop size={size} />;
  return <Monitor size={size} />;
}

/** A device avatar: a glowing fiber-optic orb in the device's colour with a device icon in the centre. */
export function Orb({
  color,
  kind,
  size = 72,
  active = false,
}: {
  color: string;
  kind?: Kind;
  size?: number;
  active?: boolean;
}) {
  const id = useId();
  return (
    <motion.div
      className="relative shrink-0"
      style={{ width: size, height: size }}
      whileHover={{ scale: 1.06, transition: { duration: 0.2 } }}
      animate={active ? { scale: [1, 1.08, 1] } : { scale: 1 }}
      transition={
        active
          ? { duration: 1.2, repeat: Infinity }
          : { type: 'spring', stiffness: 400, damping: 20 }
      }
    >
      <svg viewBox="0 0 100 100" width={size} height={size} aria-hidden>
        <defs>
          <radialGradient id={`${id}g`} cx="50%" cy="40%" r="65%">
            <stop offset="0" stopColor="#fff" stopOpacity="0.9" />
            <stop offset="0.35" stopColor={color} />
            <stop offset="1" stopColor={color} />
          </radialGradient>
          <radialGradient id={`${id}h`}>
            <stop offset="0.6" stopColor={color} stopOpacity="0.45" />
            <stop offset="1" stopColor={color} stopOpacity="0" />
          </radialGradient>
        </defs>
        <circle cx="50" cy="50" r="49" fill={`url(#${id}h)`} />
        <circle cx="50" cy="50" r="38" fill={`url(#${id}g)`} stroke="var(--outline)" strokeWidth="3" />
        <g fill="none" stroke="#fff" strokeOpacity="0.6" strokeWidth="1.8" strokeLinecap="round">
          <path d="M16 38C30 30 42 36 50 50" />
          <path d="M14 56C30 56 42 54 50 50" />
          <path d="M26 80C34 68 42 60 50 50" />
          <path d="M84 36C70 32 58 38 50 50" />
          <path d="M86 58C70 58 58 54 50 50" />
        </g>
      </svg>
      {kind && (
        <span
          className="absolute inset-0 grid place-items-center"
          style={{ color: 'var(--outline)' }}
        >
          <KindIcon kind={kind} size={size * 0.36} />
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

/** Sounds on/off. Off until someone turns it on; the choice is remembered. */
export function SoundToggle({ className = '' }: { className?: string }) {
  const [on, setOn] = useState(soundOn);
  useEffect(() => onSoundChange(() => setOn(soundOn())), []);
  return (
    <button
      onClick={() => setSound(!on)}
      aria-label={on ? 'Turn sounds off' : 'Turn sounds on'}
      aria-pressed={on}
      title={on ? 'Sounds on' : 'Sounds off'}
      data-testid="sound-toggle"
      className={`btn btn-quiet !p-2.5 ${className}`}
    >
      {on ? <Volume2 size={20} /> : <VolumeX size={20} />}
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
