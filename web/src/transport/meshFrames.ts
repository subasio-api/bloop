import type { ConnectionLog } from './connectionLog.ts';
import { FrameRoutes } from './frameRoutes.ts';
import type { Roster } from './roster.ts';

/** Relay frames for a room: they go to the peer they are for, and losing the route can end a session. */
export function roomFrames(peers: Roster, log: ConnectionLog): FrameRoutes {
  return new FrameRoutes({
    onFrame: (id, frame) => peers.get(id)?.onFrame(frame),
    onReach: (id) => peers.get(id)?.link.update(),
    // As if it left: without a direct link the session can't go on.
    onLost: (id) => {
      const p = peers.get(id);
      if (p && !p.direct) peers.gone(p);
    },
    note: (line) => log.add(line),
  });
}
