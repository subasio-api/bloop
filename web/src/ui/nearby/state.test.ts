import { describe, expect, it } from 'vitest';
import { isNearbyCode, type LinkView } from '../../platform/nearby.ts';
import { OFF, accepted, initial, onEvent, withView } from './state.ts';

const joined: LinkView = { ...OFF, role: 'joined', ssid: 'Bloop-AB3D', previous: 'eduroam' };
const offer = { kind: 'offer', ticket: 'bloop-offer1.x', files: 2, folders: 1, bytes: 900 } as const;

describe('Nearby screen state', () => {
  it('shows the safety number once linked, then offers once each', () => {
    let s = withView(initial(), joined);
    s = onEvent(s, { kind: 'linked', safety: '123456' });
    expect(s.view.safety).toBe('123456');
    s = onEvent(onEvent(s, offer), offer);
    expect(s.offers).toEqual([{ ticket: 'bloop-offer1.x', files: 2, bytes: 900 }]);
    s = accepted(s, 'bloop-offer1.x', 'receive-1');
    expect(s.offers[0].id).toBe('receive-1');
  });

  it('says which network the joiner is back on when the link ends', () => {
    let s = onEvent(withView(initial(), joined), offer);
    s = onEvent(s, { kind: 'ended', error: null });
    expect(s).toEqual({ view: OFF, offers: [], ended: 'Nearby ended. You’re back on eduroam.' });
    const host = withView(initial(), { ...OFF, role: 'hosting', code: 'BLOOPN1X' });
    expect(onEvent(host, { kind: 'ended', error: null }).ended).toBe('Nearby ended.');
    expect(onEvent(host, { kind: 'ended', error: 'busy' }).ended).toMatch(/went wrong: busy/);
  });

  it('a new view clears the old ending, and turning off drops the offers', () => {
    const ended = onEvent(onEvent(withView(initial(), joined), offer), { kind: 'ended', error: null });
    expect(withView(ended, joined).ended).toBeUndefined();
    expect(withView(onEvent(withView(initial(), joined), offer), OFF).offers).toEqual([]);
  });

  it('tells a Nearby code from other codes', () => {
    expect(isNearbyCode('  bloopn1ABCDEF\n')).toBe(true);
    expect(isNearbyCode('BLOOP1ABCDEF')).toBe(false);
    expect(isNearbyCode('7-acorn-amber')).toBe(false);
  });
});
