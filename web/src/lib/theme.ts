import { useEffect, useState } from 'react';

export type Theme = 'light' | 'dark';
const KEY = 'bloop-theme';
const COLORS: Record<Theme, string> = { light: '#f6f7fb', dark: '#0b0b10' };

const saved = (): Theme | null => {
  try {
    const v = localStorage.getItem(KEY);
    return v === 'light' || v === 'dark' ? v : null;
  } catch {
    return null;
  }
};
const system = (): Theme => (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');

export function applyTheme(t: Theme, explicit: boolean) {
  document.documentElement.dataset.theme = t;
  if (!explicit) return;
  document.querySelectorAll('meta[name=theme-color]').forEach((m) => {
    m.removeAttribute('media');
    m.setAttribute('content', COLORS[t]);
  });
}

/** Current theme plus a toggle. Follows the system until the user picks one; the choice is remembered. */
export function useTheme(): [Theme, () => void] {
  const [theme, setTheme] = useState<Theme>(() =>
    document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light',
  );
  useEffect(() => {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    const f = () => {
      if (saved()) return;
      const t = system();
      applyTheme(t, false);
      setTheme(t);
    };
    mq.addEventListener('change', f);
    return () => mq.removeEventListener('change', f);
  }, []);
  const toggle = () => {
    const next: Theme = theme === 'dark' ? 'light' : 'dark';
    try {
      localStorage.setItem(KEY, next);
    } catch {
      /* private mode: the choice just won't persist */
    }
    applyTheme(next, true);
    setTheme(next);
  };
  return [theme, toggle];
}
