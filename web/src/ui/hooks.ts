import { useBloop } from '../store.ts';
import { colorFor, effectiveExcluded, personName, type Device } from '../lib/people.ts';
import type { Mesh } from '../mesh.ts';
import { useSlice } from './useSlice.ts';

export const current: { mesh?: Mesh } = {};

/** Connected devices by key (one entry per device even if it has two tabs open). */
export function useDevices(): Device[] {
  const peers = useBloop((s) => s.peers);
  const seen = new Map<string, Device>();
  for (const p of Object.values(peers))
    if (p.device && p.state === 'connected') seen.set(p.device.key, p.device);
  return [...seen.values()];
}

export function useTargets(): Device[] {
  const excluded = useBloop((s) => s.excluded);
  const devices = useDevices();
  const out = effectiveExcluded(
    devices.map((d) => d.key),
    excluded,
  );
  return devices.filter((d) => !out.includes(d.key));
}

/** Name and color for whoever owns a device key: their merged person if any, else the device. */
export function usePersonOf() {
  const { groups, renames, known, me } = useSlice('groups', 'renames', 'known', 'me');
  return (key: string): { name: string; color: string } => {
    if (key === me?.key) return { name: 'You', color: 'var(--c-violet)' };
    const g = groups.find((x) => x.members.includes(key));
    if (g) return { name: g.name, color: colorFor(g.members[0]) };
    const d = known[key];
    return { name: d ? personName(d, renames) : 'Someone', color: colorFor(key) };
  };
}
