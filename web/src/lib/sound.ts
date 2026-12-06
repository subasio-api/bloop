// Soft optional sounds, made with Web Audio (no files to load). Off until the user turns them on.
const KEY = 'bloop-sound';
type Name = 'join' | 'send' | 'receive' | 'win';

/** Notes (Hz) and gap in seconds for each sound. Short, quiet, rounded. */
const TUNES: Record<Name, { notes: number[]; gap: number }> = {
  join: { notes: [523, 784], gap: 0.09 },
  send: { notes: [659], gap: 0 },
  receive: { notes: [784, 988], gap: 0.08 },
  win: { notes: [523, 659, 784, 1047], gap: 0.1 },
};

const listeners = new Set<() => void>();
let ctx: AudioContext | undefined;

export function soundOn(): boolean {
  try {
    return localStorage.getItem(KEY) === 'on';
  } catch {
    return false;
  }
}

export function setSound(on: boolean) {
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off');
  } catch {
    /* storage blocked: stays off */
  }
  listeners.forEach((f) => f());
  if (on) play('join', true);
}

export function onSoundChange(f: () => void) {
  listeners.add(f);
  return () => void listeners.delete(f);
}

/** Plays a sound if sounds are on. Reduced-motion users only hear them when they asked by pressing the toggle. */
export function play(name: Name, force = false) {
  if (!force && !soundOn()) return;
  try {
    const c = (ctx ??= new AudioContext());
    if (c.state === 'suspended') void c.resume();
    const t0 = c.currentTime;
    const { notes, gap } = TUNES[name];
    notes.forEach((f, i) => {
      const o = c.createOscillator();
      const g = c.createGain();
      const t = t0 + i * gap;
      o.type = 'sine';
      o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, t);
      g.gain.exponentialRampToValueAtTime(0.08, t + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t + 0.22);
      o.connect(g).connect(c.destination);
      o.start(t);
      o.stop(t + 0.25);
    });
  } catch {
    /* no audio available: silent */
  }
}
