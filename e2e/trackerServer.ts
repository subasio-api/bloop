import type { AddressInfo } from 'node:net';
import { WebSocketServer, type WebSocket } from 'ws';

interface Announce {
  action?: string;
  info_hash?: unknown;
  peer_id?: unknown;
  event?: string;
  offers?: { offer?: { type?: string; sdp?: unknown }; offer_id?: unknown }[];
  to_peer_id?: unknown;
  answer?: { type?: string; sdp?: unknown };
  offer_id?: unknown;
}

const isId = (v: unknown): v is string => typeof v === 'string' && v.length === 20;

/**
 * A small WebSocket (WebTorrent) tracker on loopback for tests, checking messages the way public
 * ones do: 20-character info hash and peer id, offers `{type: 'offer', sdp}` and answers
 * `{type: 'answer', sdp}`. Each offer goes to a different other peer in the swarm; an answer goes to
 * the peer it names. `captured` is every frame it received, as a tracker operator would see them.
 */
export async function startTracker({ port = 0, keep = true } = {}) {
  const wss = new WebSocketServer({ host: '127.0.0.1', port });
  await new Promise((r) => wss.once('listening', r));
  const swarms = new Map<string, Map<string, WebSocket>>();
  const captured: string[] = [];
  const bodies: string[] = [];
  const reply = (ws: WebSocket, m: object) => ws.send(JSON.stringify(m));
  wss.on('connection', (ws) => {
    const joined = new Set<string>();
    ws.on('close', () => {
      for (const key of joined)
        for (const swarm of swarms.values()) if (swarm.get(key) === ws) swarm.delete(key);
    });
    ws.on('message', (raw) => {
      const text = String(raw);
      if (keep) captured.push(text);
      let m: Announce;
      try {
        m = JSON.parse(text);
      } catch {
        return reply(ws, { 'failure reason': 'invalid JSON' });
      }
      if (m.action !== 'announce' || !isId(m.info_hash) || !isId(m.peer_id))
        return reply(ws, { 'failure reason': 'invalid announce' });
      const hash = m.info_hash;
      const swarm = swarms.get(hash) ?? new Map<string, WebSocket>();
      swarms.set(hash, swarm);
      if (m.event === 'stopped') return void swarm.delete(m.peer_id);
      swarm.set(m.peer_id, ws);
      joined.add(m.peer_id);
      if (m.answer !== undefined) {
        if (m.answer.type !== 'answer' || typeof m.answer.sdp !== 'string' || !isId(m.to_peer_id))
          return reply(ws, { 'failure reason': 'invalid answer' });
        if (keep) bodies.push(m.answer.sdp);
        const to = swarm.get(m.to_peer_id);
        if (to)
          reply(to, {
            action: 'announce',
            info_hash: hash,
            peer_id: m.peer_id,
            answer: m.answer,
            offer_id: m.offer_id,
          });
        return;
      }
      const offers = m.offers ?? [];
      if (
        offers.some(
          (o) => o.offer?.type !== 'offer' || typeof o.offer.sdp !== 'string' || !isId(o.offer_id),
        )
      )
        return reply(ws, { 'failure reason': 'invalid offers' });
      const others = [...swarm].filter(([id]) => id !== m.peer_id);
      offers.forEach((o, i) => {
        if (keep) bodies.push(o.offer!.sdp as string);
        const peer = others[i];
        if (peer)
          reply(peer[1], {
            action: 'announce',
            info_hash: hash,
            peer_id: m.peer_id,
            offer: o.offer,
            offer_id: o.offer_id,
          });
      });
      reply(ws, {
        action: 'announce',
        info_hash: hash,
        interval: 120,
        complete: 0,
        incomplete: swarm.size,
      });
    });
  });
  const bound = (wss.address() as AddressInfo).port;
  return {
    url: `ws://127.0.0.1:${bound}`,
    captured,
    bodies,
    close: () =>
      new Promise<void>((r) => {
        for (const ws of wss.clients) ws.terminate();
        wss.close(() => r());
      }),
  };
}
