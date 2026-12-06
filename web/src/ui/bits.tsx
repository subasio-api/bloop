import { useEffect, useState } from 'react';
import { motion } from 'motion/react';
import {
  Laptop,
  Monitor,
  Moon,
  Smartphone,
  Sparkles,
  Sun,
  Tablet,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import type { Kind } from '../lib/env.ts';
import { useTheme } from '../lib/theme.ts';
import { onSoundChange, setSound, soundOn } from '../lib/sound.ts';

/** The brand: the word "bloop" set in type. No logo art. */
export function Wordmark({ className = 'text-2xl' }: { className?: string }) {
  return (
    <span className={`wordmark ${className}`} data-testid="wordmark">
      bloop
    </span>
  );
}

export function KindIcon({ kind, size = 28 }: { kind: Kind; size?: number }) {
  if (kind === 'iphone' || kind === 'android') return <Smartphone size={size} />;
  if (kind === 'ipad') return <Tablet size={size} />;
  if (kind === 'mac') return <Laptop size={size} />;
  return <Monitor size={size} />;
}

/** A device avatar: a flat circle in the device's colour with the device icon in the centre. */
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
  return (
    <motion.div
      className="relative grid shrink-0 place-items-center rounded-full"
      style={{
        width: size,
        height: size,
        background: color,
        color: 'var(--outline)',
        boxShadow: 'var(--elev)',
      }}
      whileHover={{ scale: 1.04, transition: { duration: 0.15 } }}
      animate={active ? { scale: [1, 1.05, 1] } : { scale: 1 }}
      transition={active ? { duration: 1.2, repeat: Infinity } : { duration: 0.2, ease: 'easeOut' }}
    >
      {kind && <KindIcon kind={kind} size={size * 0.4} />}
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
      className={`btn btn-quiet !p-3 ${className}`}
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

/** Reduce effects: calms motion everywhere. Also follows the system's reduced-motion setting. */
export function ReduceToggle({ className = '' }: { className?: string }) {
  const on = useBloop((st) => st.reduceDecor);
  return (
    <button
      onClick={() => patch({ reduceDecor: !on })}
      aria-label={on ? 'Turn effects back on' : 'Reduce effects'}
      aria-pressed={on}
      title={on ? 'Effects reduced' : 'Reduce effects'}
      data-testid="reduce-toggle"
      className={`btn btn-quiet !p-3 ${className}`}
    >
      <Sparkles size={20} />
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
      className={`btn btn-quiet !p-3 ${className}`}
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
