import type { Card } from '../../lib/people.ts';

/** The card's spot is saved under its first device key, so it follows the person across reloads. */
export const keyOf = (c: Card) => c.group?.members[0] ?? c.devices[0].key;

/** Draggable devices have ids of their own, so they never collide with a desk's id. */
export const DEVICE_PREFIX = 'dev:';
export const isDevice = (id: unknown) => String(id).startsWith(DEVICE_PREFIX);
