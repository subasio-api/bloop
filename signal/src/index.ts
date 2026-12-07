import {
  Server,
  getServerByName,
  routePartykitRequest,
  type Connection,
  type ConnectionContext,
} from 'partyserver';
import {
  EMPTY_MS,
  IDLE_MS,
  MAX_FAILS,
  MAX_PEERS,
  type ClientMsg,
  type ServerMsg,
} from '@bloop/shared';
import { JoinLimiter, canSee, type Member } from './admit.ts';
import { RateLimiter, handleIce, secretOf, signToken, type RoomCheck } from './ice.ts';
import { canLock, newHostToken } from './lock.ts';

const MAX_RELAY_BYTES = 64 * 1024;
/** Encrypted relay frames (WebRTC fallback): one frame is at most 252 KB plus a small header. */
const MAX_FRAME_BYTES = 256 * 1024;
/** How often a stream of relayed frames puts the idle alarm back: writing it on each one is slow. */
const TOUCH_EVERY_MS = 60_000;
const send = (c: Connection, m: ServerMsg) => c.send(JSON.stringify(m));

/** One room per nameplate. Introduces devices and relays opaque (PAKE or encrypted SDP) messages; never sees content. */
export class Room extends Server {
  static options = { hibernate: true };

  private joinLimit = new JoinLimiter();

  private member = (c: Connection): Member | null => (c.state as Member | null) ?? null;

  async onConnect(conn: Connection, ctx: ConnectionContext) {
    const params = new URL(ctx.request.url).searchParams;
    const mode = params.get('mode');
    const others = [...this.getConnections()].filter((c) => c.id !== conn.id);
    // A reloaded tab keeps its id and can be back before its old socket is gone: drop the old one.
    for (const old of this.getConnections())
      if (old.id === conn.id && this.member(old)) old.close(4004, 'replaced');
    // Nameplates are short, so an empty room never blocks a new one: creating starts from nothing.
    // (Its old host can still come back with its token until then; see EMPTY_MS.)
    if (mode === 'create' && others.length === 0) await this.ctx.storage.deleteAll();
    const fails = (await this.ctx.storage.get<number>('fails')) ?? 0;
    const reject = (code: Extract<ServerMsg, { t: 'error' }>['code']) => {
      send(conn, { t: 'error', code });
      conn.close(4000, code);
    };
    const hostToken = await this.ctx.storage.get<string>('host');
    // The creator (or the creator coming back with its token) decides who gets in; everyone else waits.
    const isHost = mode === 'create' ? !hostToken : canLock(hostToken, params.get('host'));
    const known = (await this.ctx.storage.get<string[]>('approved')) ?? [];
    const approved = isHost || known.includes(conn.id);
    if (fails >= MAX_FAILS) return reject('locked');
    // A new device may try only a few times a minute from one address, whatever it types.
    const ip = ctx.request.headers.get('cf-connecting-ip') ?? 'local';
    if (!approved && !this.joinLimit.allow(ip)) return reject('rate-limited');
    if (mode === 'create' && (others.length > 0 || (hostToken && !isHost))) return reject('taken');
    // A room whose host has stepped out still exists: a newcomer waits for them to come back.
    if (mode !== 'create' && !isHost && !hostToken && !others.some((c) => this.member(c)?.approved))
      return reject('no-room');
    if (others.length >= MAX_PEERS) return reject('full');
    // A locked room only lets its creator back in (for example after a dropped connection).
    const locked = (await this.ctx.storage.get<boolean>('locked')) ?? false;
    if (locked && !approved) return reject('room-locked');
    const me: Member = { host: isHost, approved };
    conn.setState(me);
    // Whoever is the host is told so (and a new room gets its token now).
    if (isHost) {
      const token = mode === 'create' ? newHostToken() : hostToken!;
      await this.ctx.storage.put('host', token);
      send(conn, { t: 'host', token });
    }
    send(conn, { t: 'lock', on: locked });

    // Members get a short-lived token to fetch relay credentials from /ice.
    send(conn, {
      t: 'ice-token',
      ...(await signToken(secretOf(this.env as Cloudflare.Env), this.name)),
    });
    // A waiting device is introduced to the host only; the host sees who is waiting.
    const visible = others.filter((c) => canSee(me, this.member(c)));
    send(conn, {
      t: 'peers',
      ids: visible.map((c) => c.id),
      ...(isHost ? { pending: visible.filter((c) => !this.member(c)?.approved).map((c) => c.id) } : {}),
    });
    if (!approved) send(conn, { t: 'pending' });
    for (const c of visible)
      send(c, { t: 'join', id: conn.id, ...(!approved && this.member(c)?.host ? { pending: true } : {}) });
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
      // A long relayed transfer keeps the room from idling out.
      if (Date.now() - this.touchedAt >= TOUCH_EVERY_MS) await this.touch();
      return;
    }
    if (raw.length > MAX_RELAY_BYTES) return;
    let msg: ClientMsg;
    try {
      msg = JSON.parse(raw);
    } catch {
      return;
    }
    if (msg.t === 'relay') {
      const to = this.find(String(msg.to));
      if (to && canSee(this.member(conn), this.member(to)))
        send(to, { t: 'relay', from: conn.id, data: msg.data });
    } else if (msg.t === 'approve' || msg.t === 'deny') {
      if (!canLock(await this.ctx.storage.get<string>('host'), msg.token)) return;
      const target = this.find(String(msg.id));
      if (!target || this.member(target)?.approved) return;
      if (msg.t === 'deny') {
        send(target, { t: 'error', code: 'denied' });
        target.close(4003, 'denied');
        return;
      }
      target.setState({ host: false, approved: true } satisfies Member);
      const known = (await this.ctx.storage.get<string[]>('approved')) ?? [];
      await this.ctx.storage.put('approved', [...new Set([...known, target.id])]);
      // Only now does the newcomer meet the other members, and they meet it.
      const members = [...this.getConnections()].filter(
        (c) => c.id !== target.id && this.member(c)?.approved && !this.member(c)?.host,
      );
      send(target, { t: 'approved', ids: members.map((c) => c.id) });
      for (const c of members) send(c, { t: 'join', id: target.id });
    } else if (msg.t === 'lock') {
      // Anyone else's lock request is ignored: it changes nothing and says nothing.
      if (!canLock(await this.ctx.storage.get<string>('host'), msg.token)) return;
      const on = msg.on === true;
      await this.ctx.storage.put('locked', on);
      this.broadcast(JSON.stringify({ t: 'lock', on } satisfies ServerMsg));
    } else if (msg.t === 'bad') {
      if (!this.member(conn)?.approved) return; // a waiting device can't kick anyone
      const bad = this.find(String(msg.id));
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
    const to = this.find(new TextDecoder().decode(bytes.subarray(1, 1 + n)));
    if (!to || !canSee(this.member(conn), this.member(to))) return;
    const from = new TextEncoder().encode(conn.id);
    const out = new Uint8Array(1 + from.length + bytes.length - 1 - n);
    out[0] = from.length;
    out.set(from, 1);
    out.set(bytes.subarray(1 + n), 1 + from.length);
    to.send(out);
  }

  /** The open connection with this id. (`getConnection` throws while a replaced socket is closing.) */
  private find(id: string): Connection | undefined {
    for (const c of this.getConnections()) if (c.id === id) return c;
    return undefined;
  }

  async onClose(conn: Connection) {
    // Replaced by the same tab reloading: it never left.
    if (this.find(conn.id)) return;
    const me = this.member(conn);
    const rest = [...this.getConnections()].filter((c) => c.id !== conn.id);
    // Only those who knew this device hear that it left.
    for (const c of rest) if (!me || canSee(me, this.member(c))) send(c, { t: 'leave', id: conn.id });
    // An empty room is forgotten after a few minutes (its host can come back until then).
    if (rest.length === 0) {
      this.touchedAt = 0;
      await this.ctx.storage.setAlarm(Date.now() + EMPTY_MS);
    }
  }

  async onAlarm() {
    for (const c of this.getConnections()) {
      send(c, { t: 'error', code: 'idle' });
      c.close(4002, 'idle');
    }
    await this.ctx.storage.deleteAll();
  }

  private touchedAt = 0;

  private touch() {
    this.touchedAt = Date.now();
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
