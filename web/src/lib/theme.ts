import { useSyncExternalStore } from 'react';

export type Theme = 'light' | 'dark';
export type ThemeChoice = 'system' | Theme;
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
const query = () => matchMedia('(prefers-color-scheme: dark)');
const system = (): Theme => (query().matches ? 'dark' : 'light');
const shown = (): Theme => (document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light');

// The choice also lives in memory, so it still works where storage is blocked.
let choice: ThemeChoice | undefined;
export const themeChoice = (): ThemeChoice => (choice ??= saved() ?? 'system');

const listeners = new Set<() => void>();

function applyTheme(t: Theme) {
  document.documentElement.dataset.theme = t;
  document.querySelectorAll('meta[name=theme-color]').forEach((m) => {
    m.removeAttribute('media');
    m.setAttribute('content', COLORS[t]);
  });
  listeners.forEach((f) => f());
}

export function setThemeChoice(next: ThemeChoice) {
  choice = next;
  try {
    if (next === 'system') localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, next);
  } catch {
    /* private mode: the choice just won't persist */
  }
  applyTheme(next === 'system' ? system() : next);
}

let watching = false;
function subscribe(f: () => void) {
  if (!watching) {
    watching = true;
    query().addEventListener('change', () => {
      if (themeChoice() === 'system') applyTheme(system());
    });
  }
  listeners.add(f);
  return () => void listeners.delete(f);
}

/** Current theme plus a toggle. Follows the system until the user picks one; the choice is remembered. */
export function useTheme(): [Theme, () => void] {
  const theme = useSyncExternalStore(subscribe, shown);
  return [theme, () => setThemeChoice(theme === 'dark' ? 'light' : 'dark')];
}

export const useThemeChoice = () => useSyncExternalStore(subscribe, themeChoice);
