import { addContact } from '../lib/contacts.ts';
import { contactSecret } from '../lib/contactKey.ts';
import { identity } from '../lib/identity.ts';
import { colorFor, type Device } from '../lib/people.ts';
import { patch, useBloop } from '../store.ts';

/**
 * Saves a device from this room to "my people". `linked`: it is your own device, linked by a one-time code
 * you carried between them, so it counts as checked and trusted. Otherwise it is checked only if you
 * compared its safety code. Resolves false when nothing could be saved (another tab holds this device's
 * identity, so a contact made here would point at nothing).
 */
export async function remember(
  d: Device,
  how: { linked?: boolean; name: string; color?: string },
): Promise<boolean> {
  const me = await identity();
  if (me.throwaway) {
    patch({ warning: 'bloop is open in another tab. Save people from that tab.' });
    return false;
  }
  if (d.key === me.key) return false;
  const linked = how.linked === true;
  await addContact({
    key: d.key,
    name: how.name,
    // Proven in this room's handshake: the peer signed it with this key.
    pairSecret: contactSecret(me.secret, d.key),
    verified: linked || useBloop.getState().verified.includes(d.key),
    added: Date.now(),
    source: linked ? 'linked' : 'room',
    color: how.color ?? colorFor(d.key),
    ...(linked ? { trusted: true } : {}),
  });
  return true;
}

/** Your own device, the moment the link code exchange finishes on either side. */
export const rememberLinked = (d: Device) => remember(d, { linked: true, name: d.name });
