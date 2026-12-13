import { useEffect, useState } from 'react';
import { isSpoken, newCode, type RoomCode } from '@bloop/shared';
import { nostrRelays } from '../../lib/env.ts';
import { Mesh } from '../../mesh.ts';
import { identity } from '../../lib/identity.ts';
import { perf } from '../../lib/perf.ts';
import { KIND_NAMES, deviceKind } from '../../platform/device.ts';
import { patch, useBloop } from '../../store.ts';
import { takeSeat, type Seat } from '../../transport/seat.ts';
import { current } from '../hooks.ts';
import { go, roomPath, showPath } from '../nav.ts';

/**
 * A spoken code (typed in, no secret yet): ask the room's host for its secret first, so the room is
 * joined as from a link. 'none': nobody answered (no such code, or its words changed).
 */
async function roomSecret(code: RoomCode, skip: boolean): Promise<'ok' | 'none' | 'paused'> {
  if (skip || code.secret || !isSpoken(code.password)) return 'ok';
  const relays = nostrRelays();
  if (!relays.length) return 'ok';
  const { askSecret } = await import('../../transport/nostr/lobby.ts');
  const r = await askSecret(code.nameplate, code.password, relays);
  if (!r) return 'none';
  if ('paused' in r) return 'paused';
  code.secret = r.secret;
  return 'ok';
}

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
      Promise.all([
        identity(),
        takeSeat(code.nameplate),
        roomSecret(code, !!offline || !!only),
      ]).then(([id, taken, asked]) => {
        if (cancelled) return taken.release();
        if (asked === 'none' || asked === 'paused') {
          taken.release();
          return patch({ status: 'error', error: asked === 'none' ? 'no-room' : 'paused' });
        }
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

  // The room learned its secret (asked of the host) or new words (the host's, after wrong codes): the
  // address bar shows the code as it is now, so a reload rejoins without asking again.
  const shown = useBloop((s) => s.code);
  useEffect(() => {
    // A 1-on-1's code never goes into the address bar (`/with`), nor an offline one.
    if (!offline && !only && shown && shown.nameplate === code.nameplate) showPath(roomPath(shown));
  }, [shown, code, offline, only]);

  // In the room (let in, with its secret): keep it in Rooms so the person can come back to it.
  const waiting = useBloop((s) => s.waiting);
  const inRoom = status === 'open' && !waiting && !!shown?.secret && shown.nameplate === code.nameplate;
  useEffect(() => {
    if (!inRoom || offline || only || !shown) return;
    void import('../../lib/rooms.ts')
      .then((r) => r.rememberRoom(shown))
      .catch((e) => console.info('bloop: the room was not saved on this device:', String(e)));
  }, [inRoom, shown, offline, only]);

  useEffect(() => {
    // Two creators drew the same number: quietly draw a new code. A 1-on-1's room is fixed; both make it.
    if (create && !only && error === 'taken') go(roomPath(newCode()), { create: true }, true);
    // Reloading this page should rejoin, not try to create the room again.
    if (status === 'open' && history.state?.create) history.replaceState({ create: false }, '');
  }, [create, error, status, only]);

  return mesh;
}
