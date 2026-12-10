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

/**
 * A small NIP-01 relay on loopback for tests: checks every event's id and signature as a public
 * relay does and passes events to matching subscriptions. Ephemeral events are stored nowhere; addressable
 * ones (30000-39999) are kept, newest per author and `d` tag, and sent to a new subscription as a relay
 * does. `captured` is every frame it received, as a relay operator would see them.
 */
export async function startNostrRelay({ port = 0, keep = true } = {}) {
  const wss = new WebSocketServer({ host: '127.0.0.1', port });
  await new Promise((r) => wss.once('listening', r));
  const subs = new Map<WebSocket, Map<string, Filter[]>>();
  const captured: string[] = [];
  const events: NostrEvent[] = [];
  const addressable = new Map<string, NostrEvent>();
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
        for (const e of addressable.values())
          if (filters.some((f) => matches(f, e))) ws.send(JSON.stringify(['EVENT', msg[1], e]));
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
        if (e.kind >= 30000 && e.kind < 40000) {
          const slot = `${e.pubkey}:${e.kind}:${e.tags.find((t) => t[0] === 'd')?.[1] ?? ''}`;
          const old = addressable.get(slot);
          // NIP-01: the newest replaces the older (the lower id wins a tie).
          if (old && (old.created_at > e.created_at || (old.created_at === e.created_at && old.id < e.id)))
            return ws.send(JSON.stringify(['OK', e.id, true, 'duplicate: have a newer event']));
          addressable.set(slot, e);
        }
        ws.send(JSON.stringify(['OK', e.id, true, '']));
        for (const [peer, byId] of subs)
          for (const [sub, filters] of byId)
            if (filters.some((f) => matches(f, e))) peer.send(JSON.stringify(['EVENT', sub, e]));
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
