import { describe, expect, it } from 'vitest';
import { JoinLimiter, canSee, type Member } from './admit.ts';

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
  it('allows 5 attempts a minute per address, then refuses', () => {
    const l = new JoinLimiter();
    const t = 1_000_000;
    for (let i = 0; i < 5; i++) expect(l.allow('1.2.3.4', t + i)).toBe(true);
    expect(l.allow('1.2.3.4', t + 10)).toBe(false);
    expect(l.allow('5.6.7.8', t + 10)).toBe(true);
  });
  it('starts a fresh window after a minute', () => {
    const l = new JoinLimiter();
    const t = 1_000_000;
    for (let i = 0; i < 6; i++) l.allow('a', t);
    expect(l.allow('a', t + 61_000)).toBe(true);
  });
});
