import { same } from './ice.ts';

/** The creator's secret for locking the room: 128 random bits, never sent to other devices. */
export function newHostToken(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
}

/** True only when a creator token exists and the offered one is exactly it. */
export function canLock(stored: string | undefined | null, offered: unknown): boolean {
  return (
    typeof stored === 'string' && stored.length > 0 && typeof offered === 'string' && same(stored, offered)
  );
}
