import { describe, expect, it } from 'vitest';
import { takesAtOnce, type AcceptPrefs } from './acceptRule.ts';

const FROM = 'k-from';
const prefs = (over: Partial<AcceptPrefs> = {}): AcceptPrefs => ({
  askFirst: true,
  autoAcceptVerified: true,
  verified: [],
  keyChanged: {},
  ...over,
});

describe('accept rules (owner decision: ask first except own linked devices and "Always accept")', () => {
  it('asks about a stranger and someone saved from a room or paired', () => {
    expect(takesAtOnce(prefs(), FROM, undefined)).toBe(false);
    expect(takesAtOnce(prefs(), FROM, { source: 'room' })).toBe(false);
    expect(takesAtOnce(prefs(), FROM, { source: 'paired' })).toBe(false);
    expect(takesAtOnce(prefs(), FROM, {})).toBe(false);
    expect(takesAtOnce(prefs(), FROM, { source: 'room', alwaysAccept: false })).toBe(false);
  });

  it('takes files from your own linked devices at once', () => {
    expect(takesAtOnce(prefs(), FROM, { source: 'linked' })).toBe(true);
    expect(takesAtOnce(prefs({ autoAcceptVerified: false }), FROM, { source: 'linked' })).toBe(true);
  });

  it('takes files from someone marked "Always accept"', () => {
    expect(takesAtOnce(prefs(), FROM, { source: 'room', alwaysAccept: true })).toBe(true);
    expect(takesAtOnce(prefs(), FROM, { source: 'paired', alwaysAccept: true })).toBe(true);
  });

  it('keeps the verified-device setting', () => {
    expect(takesAtOnce(prefs({ verified: [FROM] }), FROM, undefined)).toBe(true);
    expect(takesAtOnce(prefs({ verified: [FROM], autoAcceptVerified: false }), FROM, undefined)).toBe(false);
    expect(takesAtOnce(prefs({ verified: ['k-other'] }), FROM, undefined)).toBe(false);
  });

  it('asks about a key that replaced a checked one, even if it was saved as linked or always accepted', () => {
    const changed = prefs({ keyChanged: { [FROM]: 'k-old' }, verified: [FROM] });
    expect(takesAtOnce(changed, FROM, { source: 'linked' })).toBe(false);
    expect(takesAtOnce(changed, FROM, { alwaysAccept: true })).toBe(false);
  });

  it('takes everything when the person turned "Ask me before receiving files" off', () => {
    expect(takesAtOnce(prefs({ askFirst: false }), FROM, undefined)).toBe(true);
  });
});
