import { describe, expect, it } from 'vitest';
import {
  RateLimiter,
  TOKEN_TTL_MS,
  handleIce,
  signToken,
  verifyToken,
  type RoomCheck,
} from './ice.ts';

const env = { ICE_TOKEN_SECRET: 'test-secret' };
const live: RoomCheck = async () => 'ok';
const closed: RoomCheck = async () => 'closed';
const ask = (token?: string) =>
  new Request('https://signal/ice', { headers: token ? { authorization: `Bearer ${token}` } : {} });

describe('/ice access', () => {
  it('rejects a request with no token', async () => {
    expect((await handleIce(ask(), env, live)).status).toBe(401);
  });

  it('rejects garbage and tampered tokens', async () => {
    expect((await handleIce(ask('nonsense'), env, live)).status).toBe(401);
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    expect((await handleIce(ask(token.replace(/^7/, '8')), env, live)).status).toBe(401);
    const { token: other } = await signToken('another-secret', '7');
    expect((await handleIce(ask(other), env, live)).status).toBe(401);
  });

  it('rejects an expired token', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7', Date.now() - TOKEN_TTL_MS - 1000);
    expect(await verifyToken(env.ICE_TOKEN_SECRET, token)).toBeNull();
    expect((await handleIce(ask(token), env, live)).status).toBe(401);
  });

  it('rejects a token for a room that has closed', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    expect((await handleIce(ask(token), env, closed)).status).toBe(401);
  });

  it('serves STUN to a valid token when no TURN key is configured', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    let asked = '';
    const res = await handleIce(ask(token), env, async (n) => ((asked = n), 'ok'));
    expect(res.status).toBe(200);
    expect(asked).toBe('7');
    const servers = (await res.json()) as { urls: string[] }[];
    expect(servers[0].urls[0]).toMatch(/^stun:/);
    expect(servers).toHaveLength(1);
  });

  it('adds relay credentials when a TURN key is configured', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    const fetcher = (async () =>
      Response.json({
        iceServers: [{ urls: ['turn:t'], username: 'u', credential: 'c' }],
      })) as unknown as typeof fetch;
    const res = await handleIce(
      ask(token),
      { ...env, TURN_KEY_ID: 'k', TURN_KEY_API_TOKEN: 't' },
      live,
      fetcher,
    );
    expect(((await res.json()) as unknown[]).length).toBe(2);
  });

  it('orders TURN urls UDP, then TCP, then TLS 443', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    const fetcher = (async () =>
      Response.json({
        iceServers: [
          {
            urls: [
              'turns:turn.example:443?transport=tcp',
              'turn:turn.example:3478?transport=tcp',
              'turn:turn.example:3478?transport=udp',
            ],
            username: 'u',
            credential: 'c',
          },
        ],
      })) as unknown as typeof fetch;
    const res = await handleIce(
      ask(token),
      { ...env, TURN_KEY_ID: 'k', TURN_KEY_API_TOKEN: 't' },
      live,
      fetcher,
    );
    expect(res.headers.get('x-relay-mode')).toBe('turn');
    const servers = (await res.json()) as { urls: string[] }[];
    expect(servers[1].urls).toEqual([
      'turn:turn.example:3478?transport=udp',
      'turn:turn.example:3478?transport=tcp',
      'turns:turn.example:443?transport=tcp',
    ]);
  });

  it('RELAY_MODE=do-relay never mints TURN credentials and says so', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    let called = false;
    const fetcher = (async () => ((called = true), Response.json({ iceServers: [] }))) as unknown as typeof fetch;
    const res = await handleIce(
      ask(token),
      { ...env, TURN_KEY_ID: 'k', TURN_KEY_API_TOKEN: 't', RELAY_MODE: 'do-relay' },
      live,
      fetcher,
    );
    expect(called).toBe(false);
    expect(res.headers.get('x-relay-mode')).toBe('do-relay');
    expect(((await res.json()) as unknown[]).length).toBe(1);
  });

  it('refuses with 503 when TURN is configured but no signing secret is set', async () => {
    const res = await handleIce(ask('x'), { TURN_KEY_ID: 'k', TURN_KEY_API_TOKEN: 't' }, live);
    expect(res.status).toBe(503);
  });

  it('answers 429 when the room is over its rate limit', async () => {
    const { token } = await signToken(env.ICE_TOKEN_SECRET, '7');
    expect((await handleIce(ask(token), env, async () => 'limited')).status).toBe(429);
  });
});

describe('RateLimiter', () => {
  it('allows up to the limit per window, then resets', () => {
    const r = new RateLimiter(3, 1000);
    expect([0, 1, 2, 3].map(() => r.allow(100))).toEqual([true, true, true, false]);
    expect(r.allow(1200)).toBe(true);
  });
});
