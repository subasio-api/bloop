import { Server, routePartykitRequest, type Connection, type ConnectionContext } from 'partyserver';
import { IDLE_MS, MAX_FAILS, MAX_PEERS, type ClientMsg, type ServerMsg } from '@bloop/shared';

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

    send(conn, { t: 'peers', ids: others });
    this.broadcast(JSON.stringify({ t: 'join', id: conn.id } satisfies ServerMsg), [conn.id]);
    await this.touch();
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
    if (![...this.getConnections()].some((c) => c.id !== conn.id)) await this.ctx.storage.deleteAll();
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

const cors = { 'access-control-allow-origin': '*', 'content-type': 'application/json' };
const STUN = [{ urls: ['stun:stun.cloudflare.com:3478', 'stun:stun.l.google.com:19302'] }];

async function iceServers(env: Cloudflare.Env): Promise<unknown> {
  if (!env.TURN_KEY_ID || !env.TURN_KEY_API_TOKEN) return STUN;
  // shortcut: hands relay credentials to any caller; tie them to a live room before going public.
  const r = await fetch(
    `https://rtc.live.cloudflare.com/v1/turn/keys/${env.TURN_KEY_ID}/credentials/generate-ice-servers`,
    {
      method: 'POST',
      headers: { authorization: `Bearer ${env.TURN_KEY_API_TOKEN}`, 'content-type': 'application/json' },
      body: JSON.stringify({ ttl: 4 * 3600 }),
    },
  );
  if (!r.ok) return STUN;
  const { iceServers } = (await r.json()) as { iceServers: unknown[] };
  return [...STUN, ...iceServers];
}

export default {
  async fetch(req: Request, env: Cloudflare.Env): Promise<Response> {
    if (new URL(req.url).pathname === '/ice') return new Response(JSON.stringify(await iceServers(env)), { headers: cors });
    return (await routePartykitRequest(req, env)) ?? new Response('Not found', { status: 404 });
  },
} satisfies ExportedHandler<Cloudflare.Env>;
