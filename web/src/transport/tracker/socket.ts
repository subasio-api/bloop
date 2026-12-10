import type { ClientMsg, RoomCode, ServerMsg } from '@bloop/shared';
import { MAX_PEERS } from '@bloop/shared';
import { storedHostMemory } from '../nostr/hostMemory.ts';
import { DeviceRoom, type Envelope } from '../nostr/room.ts';
import { infoHash, openBody, roomKeys, sealBody, type RoomKeys } from '../nostr/roomKeys.ts';
import type { SignalSocket } from '../signalSocket.ts';
import { TrackerPool, type Forwarded } from './trackers.ts';

const TICK_MS = 3_000;
/** A hello goes into the swarm as offers at most this often; in between only to peers we know. */
const ANNOUNCE_MS = 30_000;
/** A peer not heard from for this long is no longer sent to. */
const FORGET_MS = 60_000;

const isEnvelope = (v: unknown): v is Envelope => {
  const e = v as Envelope | null;
  return !!e && typeof e.f === 'string' && !!e.m && typeof e.m.t === 'string';
};

/**
 * Signaling through public WebSocket (WebTorrent) trackers: the same room as over Nostr
 * (`DeviceRoom`, with the topic and key made from the room code), carried in offers and answers.
 * The swarm is a hash of the topic; each body is sealed and bound to the sender's tracker id, which
 * is new every session. Like Nostr it carries no relay frames.
 */
export function openTrackerSocket(
  code: RoomCode,
  id: string,
  query: () => Record<string, string>,
  urls: string[],
): SignalSocket {
  let keys: RoomKeys | undefined;
  let pool: TrackerPool | undefined;
  let state: SignalSocket['state'] = 'connecting';
  let closed = false;
  let lastAnnounce = 0;
  /** Tracker ids heard from (sealed with our key), and when. */
  const heard = new Map<string, number>();
  /** Which tracker id each device spoke from last. */
  const trackerIdOf = new Map<string, string>();
  let outTail: Promise<unknown> = Promise.resolve();
  let inTail: Promise<unknown> = Promise.resolve();

  const deliver = (e: Envelope, body: string) => {
    const p = pool!;
    const to = e.to !== undefined ? trackerIdOf.get(e.to) : undefined;
    if (to) return p.answer(to, body);
    const now = Date.now();
    if (e.m.t === 'hello' && now - lastAnnounce >= ANNOUNCE_MS) {
      lastAnnounce = now;
      p.announce(body, MAX_PEERS);
    }
    for (const [peer, at] of heard)
      if (now - at > FORGET_MS) heard.delete(peer);
      else p.answer(peer, body);
  };

  const room = new DeviceRoom(
    id,
    {
      toApp: (m: ServerMsg) => s.onMessage(JSON.stringify(m)),
      publish: (e: Envelope) => {
        outTail = outTail
          .then(async () => {
            if (!keys || !pool) return;
            deliver(e, await sealBody(keys, pool.peerId, e));
          })
          .catch((err) => console.warn('bloop tracker send', String(err)));
      },
    },
    // The room opens only once the keys exist. Its own, apart from the Nostr room (own token).
    () => storedHostMemory(`tracker:${keys!.topic}`),
  );

  const onMessage = ({ from, body }: Forwarded) => {
    const k = keys;
    if (!k) return;
    inTail = inTail
      .then(async () => {
        const e = await openBody(k, from, body);
        if (!isEnvelope(e)) return;
        heard.set(from, Date.now());
        trackerIdOf.set(e.f, from);
        room.receive(e, from, Date.now());
      })
      .catch((err) => console.warn('bloop tracker receive', String(err)));
  };

  const onCount = (open: number) => {
    if (closed) return;
    if (open > 0 && state !== 'open') {
      state = 'open';
      lastAnnounce = 0;
      s.onOpen();
      room.start(query(), Date.now());
    } else if (open === 0 && state === 'open') {
      state = 'connecting';
      s.onClose(1006);
    }
  };

  const tick = setInterval(() => room.tick(Date.now()), TICK_MS);

  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
    frames: false,
    send(data) {
      if (typeof data !== 'string') return;
      room.client(JSON.parse(data) as ClientMsg);
    },
    get backlog() {
      return pool?.backlog ?? 0;
    },
    get state() {
      return state;
    },
    reconnect: () => pool?.retry(),
    close() {
      if (closed) return;
      closed = true;
      state = 'closing';
      clearInterval(tick);
      room.stop();
      void outTail.finally(() => {
        pool?.close();
        state = 'closed';
      });
    },
  };

  void roomKeys(code)
    .then((k) => {
      if (closed) return;
      keys = k;
      pool = new TrackerPool(urls, infoHash(k), { onMessage, onCount });
    })
    .catch((err) => {
      console.warn('bloop tracker keys', String(err));
      s.onError();
    });
  return s;
}
