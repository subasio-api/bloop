import { ed25519 } from '@noble/curves/ed25519.js';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// An iroh relay in memory: each client is reachable under its endpoint id, datagrams arrive a moment
// later, in order, unless `relay.drop` says otherwise.
const relay = vi.hoisted(() => ({
  clients: new Map<string, { hooks: { onDatagram(from: Uint8Array, d: Uint8Array): void }; key: Uint8Array }>(),
  drop: (() => false) as (d: Uint8Array) => boolean,
}));
vi.mock('./relayClient.ts', () => ({
  RelayClient: class {
    up = false;
    backlog = 0;
    private key: Uint8Array;
    constructor(
      readonly url: string,
      secret: Uint8Array,
      hooks: { onUp(): void; onDatagram(from: Uint8Array, d: Uint8Array): void },
    ) {
      this.key = ed25519.getPublicKey(secret);
      relay.clients.set(this.key.join(), { hooks, key: this.key });
      setTimeout(() => ((this.up = true), hooks.onUp()));
    }
    send(to: Uint8Array, d: Uint8Array) {
      if (relay.drop(d)) return;
      const copy = d.slice();
      setTimeout(() => relay.clients.get(to.join())?.hooks.onDatagram(this.key, copy));
    }
    close() {
      relay.clients.delete(this.key.join());
    }
  },
}));
const { IrohRelays } = await import('./irohRelays.ts');

const URL = 'wss://relay.example';
const hooks = (got: Uint8Array[]) => ({
  onFrame: (_: string, f: Uint8Array) => got.push(f),
  onReach: () => {},
  onLost: () => {},
  note: () => {},
});

function two() {
  const got = { a: [] as Uint8Array[], b: [] as Uint8Array[] };
  const a = new IrohRelays([URL], hooks(got.a));
  const b = new IrohRelays([URL], hooks(got.b));
  a.meet('B', b.card, true);
  b.meet('A', a.card, true);
  return { a, b, got };
}

const frame = (i: number) => Uint8Array.from({ length: 1000 }, (_, j) => (i + j) & 0xff);

beforeEach(() => {
  vi.useFakeTimers();
  relay.clients.clear();
  relay.drop = () => false;
});
afterEach(() => vi.useRealTimers());

describe('IrohRelays', () => {
  it('carries frames between two devices in order', async () => {
    const { a, b, got } = two();
    await vi.advanceTimersByTimeAsync(1);
    for (let i = 0; i < 20; i++) a.send('B', frame(i));
    await vi.advanceTimersByTimeAsync(100);
    expect(got.b).toEqual(Array.from({ length: 20 }, (_, i) => frame(i)));
    a.close();
    b.close();
  });

  it('keeps its stream when the same card comes again mid-transfer: no frame goes missing', async () => {
    const { a, b, got } = two();
    await vi.advanceTimersByTimeAsync(1);
    // The relay is busy: some datagrams are dropped, so frames are in flight when the card comes again.
    let n = 0;
    relay.drop = () => n++ % 7 === 3;
    for (let i = 0; i < 50; i++) {
      a.send('B', frame(i));
      if (i === 25) a.meet('B', b.card, true); // signaling said the card twice
    }
    await vi.advanceTimersByTimeAsync(20_000);
    expect(got.b.length).toBe(50);
    expect(got.b).toEqual(Array.from({ length: 50 }, (_, i) => frame(i)));
    a.close();
    b.close();
  });

  it('spreads a big transfer over its lanes, each its own endpoint on the relay', async () => {
    const { a, b, got } = two();
    expect(a.card.lanes).toHaveLength(2);
    const from = new Set<string>();
    const deliver = relay.clients;
    await vi.advanceTimersByTimeAsync(20);
    relay.drop = () => false;
    const big = (i: number) => Uint8Array.from({ length: 250 * 1024 }, (_, j) => (i * 3 + j) & 0xff);
    // Which of A's endpoints the datagrams come from.
    for (const [k, c] of deliver) {
      const on = c.hooks.onDatagram;
      c.hooks.onDatagram = (f, d) => (from.add(f.join()), on(f, d));
      deliver.set(k, c);
    }
    for (let i = 0; i < 24; i++) a.send('B', big(i));
    await vi.advanceTimersByTimeAsync(5_000);
    expect(got.b).toEqual(Array.from({ length: 24 }, (_, i) => big(i)));
    expect(from.size).toBe(6); // A's 3 lanes to B, and B's 3 answering
    a.close();
    b.close();
  });

  it('talks to an older version on one lane', async () => {
    const got = { a: [] as Uint8Array[], b: [] as Uint8Array[] };
    const a = new IrohRelays([URL], hooks(got.a));
    const b = new IrohRelays([URL], hooks(got.b));
    // Cards as an older version sends them: no lanes.
    a.meet('B', { id: b.card.id, url: URL }, true);
    b.meet('A', { id: a.card.id, url: URL }, true);
    await vi.advanceTimersByTimeAsync(5);
    for (let i = 0; i < 12; i++) a.send('B', frame(i));
    await vi.advanceTimersByTimeAsync(100);
    expect(got.b).toEqual(Array.from({ length: 12 }, (_, i) => frame(i)));
    a.close();
    b.close();
  });

  it('sends what was not acknowledged again when a device comes with a new card', async () => {
    const { a, b, got } = two();
    await vi.advanceTimersByTimeAsync(1);
    relay.drop = () => true; // nothing gets through for now
    for (let i = 0; i < 5; i++) a.send('B', frame(i));
    // B's endpoint moved (a new card): A carries what is outstanding over to it.
    const b2 = new IrohRelays([URL], hooks(got.b));
    b2.meet('A', a.card, true);
    relay.drop = () => false;
    a.meet('B', b2.card, true);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(got.b).toEqual(Array.from({ length: 5 }, (_, i) => frame(i)));
    a.close();
    b.close();
    b2.close();
  });
});
