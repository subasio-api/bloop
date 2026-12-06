import { describe, expect, it } from 'vitest';
import { ROUTE_EXPLAIN, ROUTE_LABEL, routeOf } from './route.ts';

describe('routeOf', () => {
  it('same network: both host candidates', () => expect(routeOf('host', 'host')).toBe('local'));
  it('internet: server-reflexive or peer-reflexive', () => {
    expect(routeOf('srflx', 'srflx')).toBe('internet');
    expect(routeOf('host', 'prflx')).toBe('internet');
    expect(routeOf('host', 'srflx')).toBe('internet');
  });
  it('relay when either end is a TURN candidate', () => {
    expect(routeOf('relay', 'host')).toBe('relay');
    expect(routeOf('srflx', 'relay')).toBe('relay');
  });
  it('has a label and explanation for every route', () => {
    for (const r of ['local', 'internet', 'relay'] as const) {
      expect(ROUTE_LABEL[r]).toBeTruthy();
      expect(ROUTE_EXPLAIN[r].length).toBeGreaterThan(20);
    }
  });
});
