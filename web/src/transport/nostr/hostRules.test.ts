import { describe, expect, it } from 'vitest';
import { JoinLimiter, canLock, canSee, newHostToken, type Member } from './hostRules.ts';

// The Worker's cases (signal/src/admit.test.ts, lock.test.ts), run against the host's own rules.
// "Address" becomes the sender's key: without a server there is no IP address.

const host: Member = { host: true, approved: true };
const member: Member = { host: false, approved: true };
const pending: Member = { host: false, approved: false };

describe('who may exchange messages', () => {
  it('lets the host and a newcomer talk, in both directions', () => {
    expect(canSee(host, pending)).toBe(true);
    expect(canSee(pending, host)).toBe(true);
  });
  it('keeps a pending newcomer away from every other member', () => {
    expect(canSee(pending, member)).toBe(false);
    expect(canSee(member, pending)).toBe(false);
    expect(canSee(pending, pending)).toBe(false);
  });
  it('lets approved members talk', () => {
    expect(canSee(member, member)).toBe(true);
    expect(canSee(member, host)).toBe(true);
  });
  it('refuses unknown connections', () => {
    expect(canSee(host, undefined)).toBe(false);
    expect(canSee(null, member)).toBe(false);
  });
});

describe('join rate limit', () => {
  it('allows 5 attempts a minute per sender, then refuses', () => {
    const l = new JoinLimiter();
    const t = 1_000_000;
    for (let i = 0; i < 5; i++) expect(l.allow('key-a', t + i)).toBe(true);
    expect(l.allow('key-a', t + 10)).toBe(false);
    expect(l.allow('key-b', t + 10)).toBe(true);
  });
  it('starts a fresh window after a minute', () => {
    const l = new JoinLimiter();
    const t = 1_000_000;
    for (let i = 0; i < 6; i++) l.allow('a', t);
    expect(l.allow('a', t + 61_000)).toBe(true);
  });
});

describe('host lock token', () => {
  it('makes long, unique, url-safe tokens', () => {
    const a = newHostToken();
    expect(a).toMatch(/^[A-Za-z0-9_-]{22}$/);
    expect(newHostToken()).not.toBe(a);
  });
  it('accepts only the exact stored token', () => {
    const t = newHostToken();
    expect(canLock(t, t)).toBe(true);
    expect(canLock(t, newHostToken())).toBe(false);
    expect(canLock(t, t.slice(0, -1))).toBe(false);
    expect(canLock(t, t + 'x')).toBe(false);
  });
  it('refuses when there is no stored token or the offer is not a string', () => {
    expect(canLock(undefined, 'x')).toBe(false);
    expect(canLock('', '')).toBe(false);
    expect(canLock(null, null)).toBe(false);
    expect(canLock('abc', 123)).toBe(false);
    expect(canLock('abc', null)).toBe(false);
  });
});
