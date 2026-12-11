import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { InOrder } from './inOrder.ts';

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const setup = () => {
  const got: string[] = [];
  const order = new InOrder<string>((from, m) => got.push(`${from}:${m}`), { firstMs: 250, gapMs: 2_000 });
  return { got, order };
};

describe('in order', () => {
  it('passes a sender’s messages on in the order it sent them, however they came', () => {
    const { got, order } = setup();
    order.push('a', 0, 'hi');
    // As a public relay passed a handshake on: hello before the PAKE it is sealed with.
    order.push('a', 2, 'hello');
    expect(got).toEqual(['a:hi']);
    order.push('a', 1, 'pake');
    order.push('a', 3, 'card');
    expect(got).toEqual(['a:hi', 'a:pake', 'a:hello', 'a:card']);
  });

  it('keeps each sender apart', () => {
    const { got, order } = setup();
    order.push('a', 0, '1');
    order.push('b', 0, '1');
    order.push('a', 2, '3');
    order.push('b', 1, '2');
    expect(got).toEqual(['a:1', 'b:1', 'b:2']);
  });

  it('waits a little for what a sender heard of only now sent before', () => {
    const { got, order } = setup();
    order.push('host', 41, 'hello');
    vi.advanceTimersByTime(100);
    order.push('host', 40, 'pake');
    expect(got).toEqual([]);
    vi.advanceTimersByTime(150);
    expect(got).toEqual(['host:pake', 'host:hello']);
    // Sent before we were here (a relay that reconnected was sent it again): dropped.
    order.push('host', 39, 'old news');
    order.push('host', 42, 'card');
    expect(got).toEqual(['host:pake', 'host:hello', 'host:card']);
  });

  it('gives up on a missing message after a while, and passes it on at once should it come later', () => {
    const { got, order } = setup();
    order.push('a', 0, '0');
    order.push('a', 2, '2');
    order.push('a', 3, '3');
    vi.advanceTimersByTime(1_999);
    expect(got).toEqual(['a:0']);
    vi.advanceTimersByTime(1);
    expect(got).toEqual(['a:0', 'a:2', 'a:3']);
    order.push('a', 1, '1');
    order.push('a', 4, '4');
    expect(got).toEqual(['a:0', 'a:2', 'a:3', 'a:1', 'a:4']);
  });

  it('passes on at once a message without a count, and a repeat of a count only once', () => {
    const { got, order } = setup();
    order.push('a', undefined, 'bye');
    order.push('a', 'x', 'odd');
    order.push('a', 0, '0');
    order.push('a', 2, '2');
    order.push('a', 2, 'again');
    order.push('a', 1, '1');
    expect(got).toEqual(['a:bye', 'a:odd', 'a:0', 'a:1', 'a:2']);
  });

  it('stops waiting when closed', () => {
    const { got, order } = setup();
    order.push('a', 5, '5');
    order.close();
    vi.advanceTimersByTime(5_000);
    expect(got).toEqual([]);
  });
});
