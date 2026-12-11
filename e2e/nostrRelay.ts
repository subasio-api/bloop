import type { AddressInfo } from 'node:net';
import { WebSocketServer, type WebSocket } from 'ws';
import { isValidEvent, type NostrEvent } from '../web/src/transport/nostr/event.ts';

interface Filter {
  kinds?: number[];
  authors?: string[];
  since?: number;
  [tag: `#${string}`]: string[] | undefined;
}

const matches = (f: Filter, e: NostrEvent) =>
  (!f.kinds || f.kinds.includes(e.kind)) &&
  (!f.authors || f.authors.includes(e.pubkey)) &&
  (f.since === undefined || e.created_at >= f.since) &&
  Object.entries(f)
    .filter(([k]) => k.startsWith('#'))
    .every(([k, want]) =>
      e.tags.some((t) => t[0] === k.slice(1) && (want as string[]).includes(t[1])),
    );

/** NIP-40: past its `expiration`, a relay that honours it serves the event no more. */
const expired = (e: NostrEvent) => {
  const at = Number(e.tags.find((t) => t[0] === 'expiration')?.[1]);
  return Number.isFinite(at) && at <= Date.now() / 1000;
};

const isAddressable = (kind: number) => kind >= 30000 && kind < 40000;
const isEphemeral = (kind: number) => kind >= 20000 && kind < 30000;
/**
 * Public relays (strfry, primal) write events in batches. Of a slot's events (author, kind, `d`) in one
 * batch, only the newest is kept and passed on, though every one is answered OK: a burst of addressable
 * events from one author loses all but its last (measured on nos.lol and relay.primal.net, item 9).
 */
const BATCH_MS = 100;
/**
 * Nor do they keep one author's order: relay.primal.net passed three events on as 2, 1, 3 (item 9).
 * Each live event reaches each subscriber up to this much later, so events close together trade places.
 */
const JITTER_MS = 20;

/**
 * A small NIP-01 relay on loopback for tests: checks every event's id and signature as a public
 * relay does and passes events to matching subscriptions. Regular events are kept until they expire
 * (NIP-40) and sent to a new subscription; ephemeral ones are stored nowhere; addressable ones
 * (30000-39999) are kept, newest per author and `d` tag, written in batches as public relays do (see
 * `BATCH_MS`); one that is not newer than the kept one is refused and passed to nobody. Live events
 * may arrive out of order (`JITTER_MS`). `captured` is every frame it received, as a relay operator
 * would see them.
 */
export async function startNostrRelay({ port = 0, keep = true } = {}) {
  const wss = new WebSocketServer({ host: '127.0.0.1', port });
  await new Promise((r) => wss.once('listening', r));
  const subs = new Map<WebSocket, Map<string, Filter[]>>();
  const captured: string[] = [];
  const events: NostrEvent[] = [];
  const addressable = new Map<string, NostrEvent>();
  const regular: NostrEvent[] = [];
  /** Addressable events waiting for the batch to be written: the newest per slot. */
  let batch: Map<string, NostrEvent> | undefined;
  const passOn = (e: NostrEvent) => {
    for (const [peer, byId] of subs)
      for (const [sub, filters] of byId)
        if (filters.some((f) => matches(f, e)))
          setTimeout(() => {
            if (peer.readyState === peer.OPEN) peer.send(JSON.stringify(['EVENT', sub, e]));
          }, Math.random() * JITTER_MS);
  };
  const newer = (old: NostrEvent | undefined, e: NostrEvent) =>
    // NIP-01: the newest replaces the older (the lower id wins a tie).
    !old || old.created_at < e.created_at || (old.created_at === e.created_at && e.id < old.id);
  const write = () => {
    const written = batch!;
    batch = undefined;
    for (const [slot, e] of written) {
      if (!newer(addressable.get(slot), e)) continue;
      addressable.set(slot, e);
      passOn(e);
    }
  };
  wss.on('connection', (ws) => {
    subs.set(ws, new Map());
    ws.on('close', () => subs.delete(ws));
    ws.on('message', (raw) => {
      const text = String(raw);
      if (keep) captured.push(text);
      let msg: unknown[];
      try {
        msg = JSON.parse(text);
      } catch {
        return ws.send(JSON.stringify(['NOTICE', 'invalid: not JSON']));
      }
      if (msg[0] === 'REQ') {
        const filters = msg.slice(2) as Filter[];
        subs.get(ws)!.set(String(msg[1]), filters);
        for (const e of [...regular, ...addressable.values()])
          if (!expired(e) && filters.some((f) => matches(f, e)))
            ws.send(JSON.stringify(['EVENT', msg[1], e]));
        ws.send(JSON.stringify(['EOSE', msg[1]]));
      } else if (msg[0] === 'CLOSE') {
        subs.get(ws)!.delete(String(msg[1]));
      } else if (msg[0] === 'EVENT') {
        const e = msg[1];
        if (!isValidEvent(e)) {
          const id = (e as { id?: string })?.id ?? '';
          return ws.send(JSON.stringify(['OK', id, false, 'invalid: bad id or signature']));
        }
        if (keep) events.push(e);
        if (isAddressable(e.kind)) {
          const slot = `${e.pubkey}:${e.kind}:${e.tags.find((t) => t[0] === 'd')?.[1] ?? ''}`;
          if (!newer(addressable.get(slot), e))
            return ws.send(JSON.stringify(['OK', e.id, true, 'duplicate: have a newer event']));
          ws.send(JSON.stringify(['OK', e.id, true, '']));
          if (!batch) {
            batch = new Map();
            setTimeout(write, BATCH_MS);
          }
          if (newer(batch.get(slot), e)) batch.set(slot, e);
          return;
        }
        if (!isEphemeral(e.kind) && keep) regular.push(e);
        ws.send(JSON.stringify(['OK', e.id, true, '']));
        passOn(e);
      }
    });
  });
  const bound = (wss.address() as AddressInfo).port;
  return {
    url: `ws://127.0.0.1:${bound}`,
    captured,
    events,
    close: () =>
      new Promise<void>((r) => {
        for (const ws of wss.clients) ws.terminate();
        wss.close(() => r());
      }),
  };
}
