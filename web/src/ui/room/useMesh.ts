import { useEffect, useState } from 'react';
import { newCode, type RoomCode } from '@bloop/shared';
import { Mesh } from '../../mesh.ts';
import { identity } from '../../lib/identity.ts';
import { perf } from '../../lib/perf.ts';
import { KIND_NAMES, deviceKind } from '../../platform/device.ts';
import { patch, useBloop } from '../../store.ts';
import { takeSeat, type Seat } from '../../transport/seat.ts';
import { current } from '../hooks.ts';
import { go, roomPath } from '../nav.ts';

/** The room's session, for as long as this screen shows this code. */
export function useMesh(
  code: RoomCode,
  create: boolean,
  offline?: 'host' | 'guest',
  /** A 1-on-1: the one saved person (identity key) who may come in. */
  only?: string,
) {
  const status = useBloop((s) => s.status);
  const error = useBloop((s) => s.error);
  const [mesh, setMesh] = useState<Mesh>();

  useEffect(() => {
    let mesh: Mesh | undefined;
    let seat: Seat | undefined;
    let cancelled = false;
    if (!offline && !navigator.onLine) patch({ status: 'error', error: 'offline' });
    else
      Promise.all([identity(), takeSeat(code.nameplate)]).then(([id, taken]) => {
        if (cancelled) return taken.release();
        seat = taken;
        const kind = deviceKind();
        const me = { name: KIND_NAMES[kind], kind };
        mesh = current.mesh = new Mesh(code, create, id, me, seat, offline, only);
        // Files picked in a 1-on-1 wait for that person if they aren't here yet.
        patch(only ? { oneOnOne: only, later: [only] } : { oneOnOne: undefined });
        (window as unknown as { __bloop: Mesh }).__bloop = mesh;
        setMesh(mesh);
        perf.roomShown();
      });
    return () => {
      cancelled = true;
      mesh?.leave();
      seat?.release();
      current.mesh = undefined;
      setMesh(undefined);
      patch({ status: 'idle', error: undefined, oneOnOne: undefined });
    };
  }, [code, create, offline, only]);

  useEffect(() => {
    // Two creators drew the same number: quietly draw a new code. A 1-on-1's room is fixed; both make it.
    if (create && !only && error === 'taken') go(roomPath(newCode()), { create: true }, true);
    // Reloading this page should rejoin, not try to create the room again.
    if (status === 'open' && history.state?.create) history.replaceState({ create: false }, '');
  }, [create, error, status, only]);

  return mesh;
}
