import { describe, expect, it } from 'vitest';
import { WINDOW_DEFAULTS, Window } from './window.ts';

const make = (o = {}) => new Window({ ...WINDOW_DEFAULTS, initial: 4, min: 2, max: 64, ...o });

describe('Window', () => {
  it('grows by one packet per packet acknowledged until the first loss', () => {
    const w = make();
    w.acked(4);
    expect(w.limit).toBe(8);
    w.acked(8);
    expect(w.limit).toBe(16);
  });

  it('cuts to 70% once for all the losses of one window, then grows about one packet per round trip', () => {
    const w = make();
    w.acked(16); // 20
    w.lost(10, 20);
    expect(w.limit).toBe(14);
    w.lost(15, 20); // same window: no second cut
    expect(w.limit).toBe(14);
    w.acked(14);
    expect(w.limit).toBe(15);
    w.lost(21, 40); // sent after the first cut: a new loss
    expect(w.limit).toBe(10);
  });

  it('never goes above its maximum nor below its minimum', () => {
    const w = make();
    w.acked(1000);
    expect(w.limit).toBe(64);
    for (let i = 0; i < 10; i++) w.lost(i * 100, i * 100 + 50);
    expect(w.limit).toBe(2);
  });

  it('times out from the start value, doubling up to the maximum', () => {
    const w = make({ startRtoMs: 250, maxRtoMs: 1000 });
    expect(w.rto).toBe(250);
    w.timedOut(0);
    expect(w.rto).toBe(500);
    w.timedOut(1);
    w.timedOut(2);
    expect(w.rto).toBe(1000);
    expect(w.limit).toBe(2);
  });

  it('follows the measured round trip (RFC 6298) within its bounds', () => {
    const w = make({ minRtoMs: 100, maxRtoMs: 5000 });
    w.sample(200);
    expect(w.rtt).toBe(200);
    expect(w.rto).toBe(200 + 4 * 100);
    for (let i = 0; i < 50; i++) w.sample(200);
    expect(w.rto).toBeLessThan(250);
    expect(w.rto).toBeGreaterThanOrEqual(210);
    w.sample(10_000);
    expect(w.rto).toBe(5000);
  });
});
