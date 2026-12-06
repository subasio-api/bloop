import {
  Server,
  getServerByName,
  routePartykitRequest,
  type Connection,
  type ConnectionContext,
} from 'partyserver';
import { IDLE_MS, MAX_FAILS, MAX_PEERS, type ClientMsg, type ServerMsg } from '@bloop/shared';
import { RateLimiter, handleIce, secretOf, signToken, type RoomCheck } from './ice.ts';
import { canLock, newHostToken } from './lock.ts';

const MAX_RELAY_BYTES = 64 * 1024;
/** Encrypted relay frames (WebRTC fallback): one frame is at most ~192 KB plus a small header. */
const MAX_FRAME_BYTES = 256 * 1024;
const send = (c: Connection, m: ServerMsg) => c.send(JSON.stringify(m));

/** One room per nameplate. Introduces devices and relays opaque (PAKE or encrypted SDP) messages; never sees content. */
export class Room extends Server {
  static options = { hibernate: true };

  async onConnect(conn: Connection, ctx: ConnectionContext) {
    const params = new URL(ctx.request.url).searchParams;
    const mode = params.get('mode');
    const others = [...this.getConnections()].filter((c) => c.id !== conn.id).map((c) => c.id);
    const fails = (await this.ctx.storage.get<number>('fails')) ?? 0;
    const reject = (code: Extract<ServerMsg, { t: 'error' }>['code']) => {
      send(conn, { t: 'error', code });
      conn.close(4000, code);
    };
    if (fails >= MAX_FAILS) return reject('locked');
    if (mode === 'create' && others.length > 0) return reject('taken');
    if (mode !== 'create' && others.length === 0) return reject('no-room');
    if (others.length >= MAX_PEERS) return reject('full');
    // A locked room only lets its creator back in (for example after a dropped connection).
    const locked = (await this.ctx.storage.get<boolean>('locked')) ?? false;
    const hostToken = await this.ctx.storage.get<string>('host');
    if (locked && !canLock(hostToken, params.get('host'))) return reject('room-locked');
    if (mode === 'create') {
      const token = newHostToken();
      await this.ctx.storage.put('host', token);
      send(conn, { t: 'host', token });
    }
    send(conn, { t: 'lock', on: locked });

    // Members get a short-lived token to fetch relay credentials from /ice.
    send(conn, {
      t: 'ice-token',
      ...(await signToken(secretOf(this.env as Cloudflare.Env), this.name)),
    });
    send(conn, { t: 'peers', ids: others });
    this.broadcast(JSON.stringify({ t: 'join', id: conn.id } satisfies ServerMsg), [conn.id]);
    await this.touch();
  }

  private iceLimit = new RateLimiter();

  /** Internal RPC (not reachable over HTTP): is this room live, and under its /ice rate limit? */
  async iceCheck(): Promise<'ok' | 'closed' | 'limited'> {
    const live = [...this.getConnections()].length > 0;
    return !live ? 'closed' : this.iceLimit.allow() ? 'ok' : 'limited';
  }

  async onRequest(): Promise<Response> {
    return new Response('Not found', { status: 404 });
  }

  async onMessage(conn: Connection, raw: string | ArrayBuffer) {
    if (typeof raw !== 'string') {
      this.relayFrame(conn, raw);
      return this.touch(); // a long relayed transfer keeps the room from idling out
    }
    if (raw.length > MAX_RELAY_BYTES) return;
    let msg: ClientMsg;
    try {
      msg = JSON.parse(raw);
    } catch {
      return;
    }
    if (msg.t === 'relay') {
      const to = this.getConnection(String(msg.to));
      if (to) send(to, { t: 'relay', from: conn.id, data: msg.data });
    } else if (msg.t === 'lock') {
      // Anyone else's lock request is ignored: it changes nothing and says nothing.
      if (!canLock(await this.ctx.storage.get<string>('host'), msg.token)) return;
      const on = msg.on === true;
      await this.ctx.storage.put('locked', on);
      this.broadcast(JSON.stringify({ t: 'lock', on } satisfies ServerMsg));
    } else if (msg.t === 'bad') {
      const bad = this.getConnection(String(msg.id));
      if (!bad) return;
      await this.ctx.storage.put('fails', ((await this.ctx.storage.get<number>('fails')) ?? 0) + 1);
      send(bad, { t: 'error', code: 'kicked' });
      bad.close(4001, 'kicked');
    }
    await this.touch();
  }

  /** [idLen][to id][frame] in, [idLen][from id][frame] out. The frame is ciphertext the server cannot read. */
  private relayFrame(conn: Connection, raw: ArrayBuffer) {
    if (raw.byteLength > MAX_FRAME_BYTES || raw.byteLength < 2) return;
    const bytes = new Uint8Array(raw);
    const n = bytes[0];
    if (1 + n >= bytes.length) return;
    const to = this.getConnection(new TextDecoder().decode(bytes.subarray(1, 1 + n)));
    if (!to) return;
    const from = new TextEncoder().encode(conn.id);
    const out = new Uint8Array(1 + from.length + bytes.length - 1 - n);
    out[0] = from.length;
    out.set(from, 1);
    out.set(bytes.subarray(1 + n), 1 + from.length);
    to.send(out);
  }

  async onClose(conn: Connection) {
    this.broadcast(JSON.stringify({ t: 'leave', id: conn.id } satisfies ServerMsg), [conn.id]);
    // Room is gone when the last device leaves: forget the failure count too.
    if (![...this.getConnections()].some((c) => c.id !== conn.id))
      await this.ctx.storage.deleteAll();
  }

  async onAlarm() {
    for (const c of this.getConnections()) {
      send(c, { t: 'error', code: 'idle' });
      c.close(4002, 'idle');
    }
    await this.ctx.storage.deleteAll();
  }

  private touch() {
    return this.ctx.storage.setAlarm(Date.now() + IDLE_MS);
  }
}

const checkRoom =
  (env: Cloudflare.Env): RoomCheck =>
  async (nameplate) => {
    const stub = await getServerByName(env.Room, nameplate);
    return stub.iceCheck();
  };

export default {
  async fetch(req: Request, env: Cloudflare.Env): Promise<Response> {
    if (new URL(req.url).pathname === '/ice') return handleIce(req, env, checkRoom(env));
    return (await routePartykitRequest(req, env)) ?? new Response('Not found', { status: 404 });
  },
} satisfies ExportedHandler<Cloudflare.Env>;
