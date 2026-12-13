/**
 * The host's countdown while joining by the spoken words is paused (three word changes in ten
 * minutes). Pure: the screen asks what to say at a moment.
 */

/** What the countdown says at `now` for a pause lasting until `until` (both ms): `4:07`, or nothing once it is over. */
export function pauseLeft(until: number | undefined, now: number): string | undefined {
  if (until === undefined || until <= now) return undefined;
  const seconds = Math.ceil((until - now) / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
