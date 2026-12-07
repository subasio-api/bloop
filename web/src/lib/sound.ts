// The bloop sound: the owner's two files, decoded once and played with Web Audio.
// Only things that happen *to* you make a sound; your own taps never do.

export type SoundEvent = 'file' | 'text' | 'request' | 'finished' | 'chat' | 'mention' | 'join';
export type Sound = 'bloop' | 'bloop-soft';

const SOUND_OF: Record<SoundEvent, Sound> = {
  file: 'bloop',
  text: 'bloop',
  request: 'bloop',
  finished: 'bloop',
  chat: 'bloop-soft',
  mention: 'bloop-soft',
  join: 'bloop-soft',
};

/** "Limited" items are the ones aimed at you: files, text, requests and chat that names you. */
const DIRECT: SoundEvent[] = ['file', 'text', 'request', 'mention'];

export const soundFor = (e: SoundEvent, onlyDirect: boolean): Sound | undefined =>
  onlyDirect && !DIRECT.includes(e) ? undefined : SOUND_OF[e];

export const GAP_MS = 1500;

/** At most one bloop per `gap`, so a burst of arrivals is a single sound. */
export function throttle(gap = GAP_MS) {
  let last = -Infinity;
  return (now: number) => {
    if (now - last < gap) return false;
    last = now;
    return true;
  };
}

export interface SoundSettings {
  on: boolean;
  /** 0 to 1. */
  volume: number;
  onlyDirect: boolean;
}

const KEYS = { on: 'bloop-sound', volume: 'bloop-volume', onlyDirect: 'bloop-sound-direct' };
const DEFAULTS: SoundSettings = { on: true, volume: 0.8, onlyDirect: false };

const read = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null; // storage blocked: defaults
  }
};

function load(): SoundSettings {
  const v = Number(read(KEYS.volume) ?? DEFAULTS.volume);
  return {
    on: read(KEYS.on) !== 'off',
    volume: v >= 0 && v <= 1 ? v : DEFAULTS.volume,
    onlyDirect: read(KEYS.onlyDirect) === 'on',
  };
}

const listeners = new Set<() => void>();
let settings: SoundSettings | undefined;

export const soundSettings = (): SoundSettings => (settings ??= load());

export function setSoundSettings(change: Partial<SoundSettings>) {
  settings = { ...soundSettings(), ...change };
  try {
    localStorage.setItem(KEYS.on, settings.on ? 'on' : 'off');
    localStorage.setItem(KEYS.volume, String(settings.volume));
    localStorage.setItem(KEYS.onlyDirect, settings.onlyDirect ? 'on' : 'off');
  } catch {
    /* storage blocked: the choice lasts until the page closes */
  }
  listeners.forEach((f) => f());
}

export function onSoundChange(f: () => void) {
  listeners.add(f);
  return () => void listeners.delete(f);
}

let ctx: AudioContext | undefined;
/** Older iPhones only have the prefixed name. */
const AudioCtx = () =>
  globalThis.AudioContext ??
  (globalThis as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
const context = () => (ctx ??= new (AudioCtx())());
const buffers: Partial<Record<Sound, Promise<AudioBuffer>>> = {};

function buffer(name: Sound): Promise<AudioBuffer> {
  return (buffers[name] ??= fetch(`/sounds/${name}.mp3`)
    .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(`sound ${r.status}`))))
    .then((bytes) => context().decodeAudioData(bytes))
    .catch((e) => {
      delete buffers[name]; // try again next time
      throw e;
    }));
}

/** Browsers (iOS above all) only let audio start from a tap: wake it on any tap or key. */
function unlock() {
  try {
    const c = context();
    if (c.state === 'running') return;
    void c.resume();
    const s = c.createBufferSource();
    s.buffer = c.createBuffer(1, 1, 22050); // one silent sample, which iOS needs
    s.connect(c.destination);
    s.start();
  } catch {
    /* no audio available */
  }
}

/** For the self-test: is sound allowed to play yet? Gives a tap's unlock a moment to finish. */
export async function audioState(): Promise<string> {
  try {
    const c = context();
    if (c.state !== 'running')
      await Promise.race([c.resume(), new Promise((r) => setTimeout(r, 1000))]);
    return c.state;
  } catch {
    return 'not available';
  }
}

/** Call once at startup: decodes both sounds so the first bloop is instant. */
export function initSound() {
  try {
    // Where the browser exposes it, behave like a notification: the phone's silent switch wins.
    const session = (navigator as { audioSession?: { type: string } }).audioSession;
    if (session) session.type = 'ambient';
    for (const e of ['pointerdown', 'touchend', 'keydown'])
      addEventListener(e, unlock, { capture: true, passive: true });
    for (const name of ['bloop', 'bloop-soft'] as const) void buffer(name).catch(() => {});
  } catch {
    /* no audio available: silent */
  }
}

async function start(name: Sound, volume: number) {
  const asked = performance.now();
  try {
    const sound = await buffer(name);
    const c = context();
    if (c.state !== 'running') await c.resume();
    // Audio that was still locked would otherwise bloop long after the event, on the next tap.
    if (performance.now() - asked > 1000) return;
    const source = c.createBufferSource();
    const gain = c.createGain();
    source.buffer = sound;
    gain.gain.value = volume;
    source.connect(gain);
    gain.connect(c.destination);
    source.start();
  } catch {
    /* no audio available: silent */
  }
}

const mayPlay = throttle();

/** Something happened to you: bloop, if the settings and the throttle allow it. */
export function bloop(event: SoundEvent) {
  const { on, volume, onlyDirect } = soundSettings();
  const name = on ? soundFor(event, onlyDirect) : undefined;
  if (name && mayPlay(performance.now())) void start(name, volume);
}

/** The "Test sound" button in settings: the one sound you ask for yourself. */
export const testSound = () => void start('bloop', soundSettings().volume);
