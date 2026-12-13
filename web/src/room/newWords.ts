import type { RoomCode } from '@bloop/shared';
import { patch } from '../store.ts';

/** The room's spoken code changed: links keep working (they carry the room's secret), the words are new. */
export function takeNewWords(code: RoomCode, password: string, pausedUntil?: number) {
  code.password = password;
  patch({
    code: { ...code },
    spokenPausedUntil: pausedUntil,
    warning: pausedUntil
      ? 'Someone kept guessing this room’s code, so joining by the spoken code is paused for a few minutes. Links and QR codes still work.'
      : 'Someone typed a wrong code three times, so this room has new words. Share the new code.',
  });
}
