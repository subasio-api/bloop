import { describe, expect, it, vi } from 'vitest';
import type { IrohRelayHooks, RelayCard } from './iroh/irohRelays.ts';
import type { Signaling } from './signaling.ts';

// A stand-in for the iroh relays: records what it is asked, reaches whoever `reach` holds.
const fake = vi.hoisted(() => ({
  hooks: undefined as unknown as IrohRelayHooks,
  reach: new Set<string>(),
  sent: [] as string[],
  met: [] as [string, boolean][],
}));
vi.mock('./iroh/irohRelays.ts', () => ({
  IrohRelays: class {
    constructor(_urls: string[], hooks: IrohRelayHooks) {
      fake.hooks = hooks;
    }
    card = { id: 'me', url: 'wss://relay' };
    meet = (id: string, _card: RelayCard, connect: boolean) => fake.met.push([id, connect]);
    connect = () => {};
    reaches = (id: string) => fake.reach.has(id);
    send = (id: string) => fake.sent.push(id);
    backlog = () => 7;
    forget = () => {};
    close = () => {};
  },
}));
vi.mock('../lib/env.ts', () => ({ irohRelays: () => [] }));
const { FrameRoutes } = await import('./frameRoutes.ts');

function setup(worker: string[]) {
  const toWorker: string[] = [];
  const signaling = {
    framesTo: (id: string) => worker.includes(id),
    frame: (id: string) => toWorker.push(id),
    backlog: 99,
  } as unknown as Signaling;
  const lost: string[] = [];
  const routes = new FrameRoutes(
    signaling,
    { onFrame: () => {}, onReach: () => {}, onLost: (id) => lost.push(id), note: () => {} },
    ['wss://relay'],
  );
  fake.sent.length = 0;
  fake.met.length = 0;
  fake.reach.clear();
  return { routes, toWorker, lost };
}

describe('relay frames: the Worker, else an iroh relay', () => {
  it('sends through the Worker while it shows the device, else through the iroh relay', () => {
    const { routes, toWorker } = setup(['W']);
    fake.reach.add('I');
    expect(routes.reaches('W')).toBe(true);
    expect(routes.reaches('I')).toBe(true);
    expect(routes.reaches('X')).toBe(false);
    routes.send('W', new Uint8Array(1));
    routes.send('I', new Uint8Array(1));
    expect(toWorker).toEqual(['W']);
    expect(fake.sent).toEqual(['I']);
    expect(routes.backlog('W')).toBe(99);
    expect(routes.backlog('I')).toBe(7);
  });

  it('goes to the iroh relay for a card only when the Worker doesn’t reach that device', () => {
    const { routes } = setup(['W']);
    routes.meet('W', { id: 'x', url: 'wss://relay' });
    routes.meet('I', { id: 'y', url: 'wss://relay' });
    expect(fake.met).toEqual([
      ['W', false],
      ['I', true],
    ]);
  });

  it('counts a device as lost only when the Worker doesn’t show it either', () => {
    const { lost } = setup(['W']);
    fake.hooks.onLost('W');
    fake.hooks.onLost('I');
    expect(lost).toEqual(['I']);
  });

  it('has no iroh route, and no card, without relays', () => {
    const signaling = { framesTo: () => false } as unknown as Signaling;
    const routes = new FrameRoutes(
      signaling,
      { onFrame: () => {}, onReach: () => {}, onLost: () => {}, note: () => {} },
      [],
    );
    expect(routes.card).toBeUndefined();
    expect(routes.reaches('I')).toBe(false);
  });
});
