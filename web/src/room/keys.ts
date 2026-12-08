import type { Device } from '../lib/people.ts';
import { patch, useBloop } from '../store.ts';

/**
 * A device with a new key but the same name as one the person verified, which is not here now: its key
 * changed (or someone is posing as it). Nothing is sent to it or accepted from it until it's re-verified.
 * `here`: is a device with this key connected now?
 */
export function checkKeyChange(d: Device, here: (key: string) => boolean) {
  const s = useBloop.getState();
  if (s.verified.includes(d.key) || s.keyChanged[d.key]) return;
  const norm = (n: string) => n.trim().toLowerCase();
  const old = s.verified.find(
    (k) =>
      k !== d.key &&
      s.verifiedNames[k] !== undefined &&
      norm(s.verifiedNames[k]) === norm(d.name) &&
      !here(k),
  );
  if (!old) return;
  patch((st) => ({
    keyChanged: { ...st.keyChanged, [d.key]: old },
    warning: `${d.name}’s security key changed since you verified it, so bloop won’t send anything to it until you check its new safety code. Tap the lock on its card.`,
  }));
}

/** A verified device may be renamed: remember its latest name, which is how a changed key is spotted. */
export function keepVerifiedName(d: Device) {
  patch((s) =>
    s.verified.includes(d.key) && s.verifiedNames[d.key] !== d.name
      ? { verifiedNames: { ...s.verifiedNames, [d.key]: d.name } }
      : {},
  );
}
