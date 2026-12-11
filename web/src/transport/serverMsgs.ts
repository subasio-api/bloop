import type { ServerMsg } from '@bloop/shared';
import type { GameCtl } from '../lib/gameCtl.ts';
import type { Relay } from '../lib/offline.ts';
import { patch, type RoomError } from '../store.ts';
import type { Door } from './door.ts';
import type { Roster } from './roster.ts';
import type { Seat } from './seat.ts';

/** What the room's server messages act on (provided by `Mesh`). */
export interface ServerMsgHost {
  readonly peers: Roster;
  readonly door: Door;
  readonly games: GameCtl;
  readonly seat: Seat;
  /** The room exists now: a reconnect must not create a new one or fail on an empty one. */
  joined(): void;
  fail(error: RoomError): void;
  /** Host: wrong codes changed the room's spoken words. */
  newWords(password: string, pausedUntil?: number): void;
}

/** A message from the signaling server: who is here, who arrives and leaves, the door, relayed handshakes. */
export function onServerMsg(h: ServerMsgHost, m: ServerMsg) {
  const { peers, door } = h;
  switch (m.t) {
    case 'peers':
      h.joined();
      patch({ status: 'open' });
      door.stillWaiting(m.pending ?? []);
      peers.sync(m.ids);
      break;
    case 'pending':
      door.waitForHost();
      break;
    case 'approved':
      door.letIn();
      for (const id of m.ids) if (!peers.get(id)) peers.connect(id);
      break;
    case 'host':
      door.setHost(m.token);
      h.seat.keepHostToken(m.token);
      patch({ host: true });
      break;
    case 'lock':
      patch({ locked: m.on });
      break;
    case 'code':
      h.newWords(m.password, m.pausedUntil);
      break;
    case 'join':
      if (!door.arrived(m.id, m.pending)) return;
      if (!peers.get(m.id)?.connected) peers.connect(m.id);
      break;
    case 'leave': {
      door.left(m.id);
      // A device whose signaling dropped can still be connected directly; keep it until WebRTC says otherwise.
      const p = peers.left(m.id);
      // But a game with them can't go on: the room says they left, which beats waiting for WebRTC to time out.
      if (p?.device) h.games.peerGone(p.device.key);
      // Without a direct link there is no way to reach it any more.
      if (p && !p.direct) peers.gone(p, false);
      break;
    }
    case 'relay': {
      if (door.isBlocked(m.from)) break;
      const d = m.data as Relay;
      let p = peers.get(m.from);
      // A fresh PAKE message on a finished peer means the other side restarted the connection.
      if (!p || (d.k === 'pake' && p.pakeDone)) p = peers.connect(m.from);
      p.handle(d);
      break;
    }
    case 'error':
      // Turned away: the host ignores this id from now on, so the next visit takes a new one.
      if (m.code === 'denied' || m.code === 'kicked') h.seat.forget();
      h.fail(m.code === 'kicked' ? 'wrong-code' : m.code);
  }
}
