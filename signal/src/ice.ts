/** Short-lived signed tokens that let a device in a live room fetch relay credentials from `/ice`. */

export const TOKEN_TTL_MS = 5 * 60 * 1000;
export const ICE_RATE_LIMIT = 30; // /ice calls per room per window
export const ICE_RATE_WINDOW_MS = 60 * 1000;

const enc = new TextEncoder();

const b64url = (buf: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buf)))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');

async function hmac(secret: string, data: string): Promise<string> {
  const key = await crypto.subtle.importKey(
    'raw',
    enc.encode(secret),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign'],
  );
  return b64url(await crypto.subtle.sign('HMAC', key, enc.encode(data)));
}

export function same(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
}

/** Token format: `<nameplate>.<expiry ms>.<hmac>`. */
export async function signToken(
  secret: string,
  nameplate: string,
  now = Date.now(),
): Promise<{ token: string; exp: number }> {
  const exp = now + TOKEN_TTL_MS;
  return { token: `${nameplate}.${exp}.${await hmac(secret, `${nameplate}.${exp}`)}`, exp };
}

/** Returns the nameplate if the token is genuine and unexpired, otherwise null. */
export async function verifyToken(
  secret: string,
  token: string,
  now = Date.now(),
): Promise<string | null> {
  const parts = token.split('.');
  if (parts.length !== 3) return null;
  const [nameplate, expStr, sig] = parts;
  const exp = Number(expStr);
  if (!/^\d{1,3}$/.test(nameplate) || !Number.isFinite(exp) || exp <= now) return null;
  return same(sig, await hmac(secret, `${nameplate}.${exp}`)) ? nameplate : null;
}

/** Fixed-window counter: true while the caller is still under the limit. */
export class RateLimiter {
  private start = 0;
  private count = 0;
  constructor(
    private limit = ICE_RATE_LIMIT,
    private windowMs = ICE_RATE_WINDOW_MS,
  ) {}
  allow(now = Date.now()): boolean {
    if (now - this.start >= this.windowMs) {
      this.start = now;
      this.count = 0;
    }
    return ++this.count <= this.limit;
  }
}

export type RoomCheck = (nameplate: string) => Promise<'ok' | 'closed' | 'limited'>;

export interface IceEnv {
  ICE_TOKEN_SECRET?: string;
  TURN_KEY_ID?: string;
  TURN_KEY_API_TOKEN?: string;
  /** `turn` (default) or `do-relay`. */
  RELAY_MODE?: string;
}

/** Used only when `ICE_TOKEN_SECRET` isn't set (local dev). Production must set the secret. */
export const DEV_SECRET = 'bloop-dev-only-secret';
export const secretOf = (env: IceEnv) => env.ICE_TOKEN_SECRET || DEV_SECRET;

export const STUN = [{ urls: ['stun:stun.cloudflare.com:3478', 'stun:stun.l.google.com:19302'] }];

export type RelayMode = 'turn' | 'do-relay';
/** `turn` (default): relay through TURN. `do-relay`: no TURN; clients fall back to the room's WebSocket relay. */
export const relayModeOf = (env: IceEnv): RelayMode =>
  env.RELAY_MODE === 'do-relay' ? 'do-relay' : 'turn';

/** Ladder order within one server: UDP first, then TCP, then TLS on 443. Everything else keeps its place. */
const rank = (u: string) =>
  /^stun:/i.test(u) ? 0 : /^turn:.*transport=udp/i.test(u) || (/^turn:/i.test(u) && !/transport=/i.test(u)) ? 1 : /^turn:/i.test(u) ? 2 : /^turns:/i.test(u) ? 3 : 4;

export function orderTurnUrls(servers: unknown[]): unknown[] {
  return servers.map((s) => {
    const urls = (s as { urls?: string | string[] }).urls;
    if (!urls) return s;
    const list = [urls].flat();
    return { ...(s as object), urls: [...list].sort((a, b) => rank(a) - rank(b)) };
  });
}

export async function turnServers(env: IceEnv, fetcher: typeof fetch = fetch): Promise<unknown[]> {
  if (relayModeOf(env) === 'do-relay') return STUN;
  if (!env.TURN_KEY_ID || !env.TURN_KEY_API_TOKEN) return STUN;
  const r = await fetcher(
    `https://rtc.live.cloudflare.com/v1/turn/keys/${env.TURN_KEY_ID}/credentials/generate-ice-servers`,
    {
      method: 'POST',
      headers: {
        authorization: `Bearer ${env.TURN_KEY_API_TOKEN}`,
        'content-type': 'application/json',
      },
      body: JSON.stringify({ ttl: 4 * 3600 }),
    },
  ).catch(() => null);
  if (!r?.ok) return STUN;
  const { iceServers } = (await r.json()) as { iceServers: unknown[] };
  return [...STUN, ...orderTurnUrls(iceServers)];
}

const cors = {
  'access-control-allow-origin': '*',
  'access-control-expose-headers': 'x-relay-mode',
  'access-control-allow-headers': 'authorization',
  'access-control-allow-methods': 'GET, OPTIONS',
};

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { ...cors, 'content-type': 'application/json' },
  });

/** GET /ice with `Authorization: Bearer <token>`. */
export async function handleIce(
  req: Request,
  env: IceEnv,
  checkRoom: RoomCheck,
  fetcher: typeof fetch = fetch,
): Promise<Response> {
  if (req.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });
  // TURN is configured but the signing secret isn't: refuse rather than accept tokens forged with the public dev key.
  if (env.TURN_KEY_ID && !env.ICE_TOKEN_SECRET) return json({ error: 'misconfigured' }, 503);
  const auth = req.headers.get('authorization') ?? '';
  const token = auth.startsWith('Bearer ') ? auth.slice(7) : '';
  const nameplate = token ? await verifyToken(secretOf(env), token) : null;
  if (!nameplate) return json({ error: 'unauthorized' }, 401);
  const room = await checkRoom(nameplate);
  if (room === 'closed') return json({ error: 'unauthorized' }, 401);
  if (room === 'limited') return json({ error: 'rate-limited' }, 429);
  const res = json(await turnServers(env, fetcher));
  res.headers.set('x-relay-mode', relayModeOf(env));
  return res;
}
