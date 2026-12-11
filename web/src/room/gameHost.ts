import type { GameIO } from '../lib/game/session.ts';
import { personName } from '../lib/people.ts';
import { useBloop } from '../store.ts';
import type { Peer } from '../transport/peer.ts';

/** What the minigames need from the room: who is here, sending over the encrypted channel, and names. */
export function gameHost(me: () => string, connected: () => Peer[]): GameIO {
  return {
    me,
    send: (keys, g) => {
      for (const p of connected()) if (keys.includes(p.device!.key)) p.send({ t: 'game', g });
    },
    connected: () => connected().map((p) => p.device!.key),
    name: (key) => {
      const s = useBloop.getState();
      const d = s.known[key];
      const group = s.groups.find((g) => g.members.includes(key));
      return group?.name ?? (d ? personName(d, s.renames) : 'Someone');
    },
  };
}
