import {
  Server,
  getServerByName,
  routePartykitRequest,
  type Connection,
  type ConnectionContext,
} from 'partyserver';
import { IDLE_MS, MAX_FAILS, MAX_PEERS, type ClientMsg, type ServerMsg } from '@bloop/shared';
import { RateLimiter, handleIce, secretOf, signToken, type RoomCheck } from './ice.ts';

const MAX_RELAY_BYTES = 64 * 1024;
const send = (c: Connection, m: ServerMsg) => c.send(JSON.stringify(m));

/** One room per nameplate. Introduces devices and relays opaque (PAKE or encrypted SDP) messages; never sees content. */
export class Room extends Server {
  static options = { hibernate: true };

  async onConnect(conn: Connection, ctx: ConnectionContext) {
    const mode = new URL(ctx.request.url).searchParams.get('mode');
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

  /** Internal: the Worker asks whether this room is live and under its /ice rate limit. */
  async onRequest(req: Request): Promise<Response> {
    if (new URL(req.url).pathname.endsWith('/ice-check')) {
      const live = [...this.getConnections()].length > 0;
      const status = !live ? 'closed' : this.iceLimit.allow() ? 'ok' : 'limited';
      return Response.json({ status });
    }
    return new Response('Not found', { status: 404 });
  }

  async onMessage(conn: Connection, raw: string | ArrayBuffer) {
    if (typeof raw !== 'string' || raw.length > MAX_RELAY_BYTES) return;
    let msg: ClientMsg;
    try {
      msg = JSON.parse(raw);
    } catch {
      return;
    }
    if (msg.t === 'relay') {
      const to = this.getConnection(String(msg.to));
      if (to) send(to, { t: 'relay', from: conn.id, data: msg.data });
    } else if (msg.t === 'bad') {
      const bad = this.getConnection(String(msg.id));
      if (!bad) return;
      await this.ctx.storage.put('fails', ((await this.ctx.storage.get<number>('fails')) ?? 0) + 1);
      send(bad, { t: 'error', code: 'kicked' });
      bad.close(4001, 'kicked');
    }
    await this.touch();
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
    const r = await stub.fetch('https://room/ice-check');
    return ((await r.json()) as { status: 'ok' | 'closed' | 'limited' }).status;
  };

export default {
  async fetch(req: Request, env: Cloudflare.Env): Promise<Response> {
    if (new URL(req.url).pathname === '/ice') return handleIce(req, env, checkRoom(env));
    return (await routePartykitRequest(req, env)) ?? new Response('Not found', { status: 404 });
  },
} satisfies ExportedHandler<Cloudflare.Env>;
