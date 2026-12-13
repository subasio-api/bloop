// What is remembered on this device: loading it into the store at start, and saving every change.
import { get, set } from 'idb-keyval';
import type { Group, Renames } from './lib/people.ts';
import { cleanLayout, type Layout } from './lib/scene.ts';
import { cleanDecor } from './lib/decor.ts';
import { useBloop } from './store.ts';

const PREF_KEYS = [
  'groups',
  'renames',
  'excluded',
  'layout',
  'verified',
  'verifiedNames',
  'decor',
  'reduceDecor',
  'askFirst',
  'autoAcceptVerified',
  'notifyLevel',
  'discreet',
  'userName',
  'deviceName',
  'onboarded',
  'privateMode',
  'hideTorUse',
  'capMBps',
  'pauseMetered',
  'keepHistory',
] as const;
type PrefKey = (typeof PREF_KEYS)[number];
const LS_PREFIX = 'bloop-pref:';

/** "Reduce effects": CSS (index.css) calms every animation and transition when data-reduce is set on <html>. */
function applyReduce(on: boolean) {
  document.documentElement.dataset.reduce = on ? 'true' : 'false';
}

function readBackup(key: PrefKey): unknown {
  try {
    const raw = localStorage.getItem(LS_PREFIX + key);
    return raw === null ? undefined : JSON.parse(raw);
  } catch {
    return undefined;
  }
}

/** Writes go to IndexedDB strictly in order, one at a time, always with the latest value. */
let queue: Promise<unknown> = Promise.resolve();
const dirty = new Set<PrefKey>();

function flushPrefs(): Promise<unknown> {
  for (const key of [...dirty]) {
    dirty.delete(key);
    queue = queue.then(() => set(key, useBloop.getState()[key])).catch(() => {});
  }
  return queue;
}

/**
 * Renames, merges and the send selection stay on this device only.
 * State updates first. A synchronous localStorage copy is written at once, so a reload
 * right after an edit can't lose it; IndexedDB follows through the ordered queue.
 */
export async function loadPrefs() {
  const idb = await Promise.all(PREF_KEYS.map((k) => get(k).catch(() => undefined)));
  // The localStorage copy is written synchronously on every change, so when present it is at least as new as IndexedDB.
  const [
    groups,
    renames,
    excluded,
    layout,
    verified,
    verifiedNames,
    decor,
    reduceDecor,
    askFirst,
    autoAcceptVerified,
    notifyLevel,
    discreet,
    userName,
    deviceName,
    onboarded,
    privateMode,
    hideTorUse,
    capMBps,
    pauseMetered,
    keepHistory,
  ] = PREF_KEYS.map((k, i) => readBackup(k) ?? idb[i]) as [
    Group[]?,
    Renames?,
    string[]?,
    Layout?,
    string[]?,
    Record<string, string>?,
    unknown?,
    boolean?,
    boolean?,
    boolean?,
    unknown?,
    boolean?,
    unknown?,
    unknown?,
    boolean?,
    boolean?,
    boolean?,
    unknown?,
    boolean?,
    boolean?,
  ];
  useBloop.setState({
    groups: groups ?? [],
    renames: renames ?? {},
    excluded: excluded ?? [],
    layout: cleanLayout(layout),
    verified: verified ?? [],
    verifiedNames: verifiedNames ?? {},
    decor: cleanDecor(decor),
    reduceDecor: reduceDecor === true,
    // Owner decision: on unless the person turned it off (linked devices and "Always accept" skip it).
    askFirst: askFirst !== false,
    autoAcceptVerified: autoAcceptVerified !== false,
    notifyLevel: notifyLevel === 'all' || notifyLevel === 'none' ? notifyLevel : 'limited',
    discreet: discreet !== false,
    userName: typeof userName === 'string' ? userName.slice(0, 40) : '',
    deviceName: typeof deviceName === 'string' ? deviceName.slice(0, 40) : '',
    onboarded: onboarded === true,
    privateMode: privateMode === true,
    hideTorUse: hideTorUse === true,
    capMBps: typeof capMBps === 'number' && capMBps > 0 && capMBps <= 1000 ? capMBps : 0,
    pauseMetered: pauseMetered !== false,
    keepHistory: keepHistory !== false,
    prefsLoaded: true,
  });
  applyReduce(useBloop.getState().reduceDecor);
  useBloop.subscribe((s, prev) => {
    if (s.reduceDecor !== prev.reduceDecor) applyReduce(s.reduceDecor);
    for (const key of PREF_KEYS) {
      if (s[key] === prev[key]) continue;
      try {
        localStorage.setItem(LS_PREFIX + key, JSON.stringify(s[key]));
      } catch {
        // Storage full or blocked: drop the stale copy so IndexedDB (which gets the new value) wins on load.
        try {
          localStorage.removeItem(LS_PREFIX + key);
        } catch {
          /* blocked entirely */
        }
      }
      dirty.add(key);
    }
    void flushPrefs();
  });
  addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') void flushPrefs();
  });
  addEventListener('pagehide', () => void flushPrefs());
}
