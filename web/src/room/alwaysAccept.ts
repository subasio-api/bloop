import { getContact, setAlwaysAccept } from '../lib/contacts.ts';
import type { Device } from '../lib/people.ts';
import { remember } from './remember.ts';

/**
 * "Always accept from <name>": saves the device to my people if it isn't saved yet (as "Save to my
 * people" does), then marks it so its files arrive without asking. Resolves false when nothing could be
 * saved (another tab holds this device's identity; `remember` says so).
 */
export async function alwaysAcceptFrom(d: Device, how: { name: string; color?: string }): Promise<boolean> {
  if (!(await getContact(d.key)) && !(await remember(d, how))) return false;
  await setAlwaysAccept(d.key, true);
  return true;
}
