import { describe, expect, it } from 'vitest';
import { relayRoute, ROUTE_EXPLAIN, ROUTE_LABEL, routeOf, type Route } from './route.ts';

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
});

describe('relayRoute', () => {
  it('is a relay while a direct path may still open, and a slow route once it has failed', () => {
    expect(relayRoute(false)).toBe('relay');
    expect(relayRoute(true)).toBe('slow');
  });
});

describe('route labels', () => {
  const labels: Record<Route, string> = {
    local: 'Nearby',
    internet: 'Direct',
    relay: 'Relay',
    tor: 'Tor',
    slow: 'Slow route',
  };
  it('names every route in plain words', () => {
    expect(ROUTE_LABEL).toEqual(labels);
  });
  it('explains every route', () => {
    for (const r of Object.keys(labels) as Route[]) expect(ROUTE_EXPLAIN[r].length).toBeGreaterThan(20);
  });
  it('no longer offers a "Direct only" switch', () => {
    for (const r of Object.keys(labels) as Route[]) expect(ROUTE_EXPLAIN[r]).not.toContain('Direct only');
  });
  it('points a slow route to Boost speed, the button beside it, not to a dead end', () => {
    expect(ROUTE_EXPLAIN.slow).toContain('Boost speed');
    expect(ROUTE_EXPLAIN.slow).not.toContain('Nearby is faster');
  });
});
