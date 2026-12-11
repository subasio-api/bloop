import { describe, expect, it, vi } from 'vitest';
import type { IrohRelayHooks, RelayCard } from './iroh/irohRelays.ts';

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

function setup() {
  const lost: string[] = [];
  const reached: string[] = [];
  const routes = new FrameRoutes(
    { onFrame: () => {}, onReach: (id) => reached.push(id), onLost: (id) => lost.push(id), note: () => {} },
    ['wss://relay'],
  );
  fake.sent.length = 0;
  fake.met.length = 0;
  fake.reach.clear();
  return { routes, lost, reached };
}

describe('relay frames over an iroh relay', () => {
  it('sends to a device the relay reaches, and counts its backlog', () => {
    const { routes } = setup();
    fake.reach.add('I');
    expect(routes.reaches('I')).toBe(true);
    expect(routes.reaches('X')).toBe(false);
    routes.send('I', new Uint8Array(1));
    expect(fake.sent).toEqual(['I']);
    expect(routes.backlog('I')).toBe(7);
  });

  it('goes to the iroh relay as soon as a device’s card arrives', () => {
    const { routes } = setup();
    routes.meet('I', { id: 'y', url: 'wss://relay' });
    expect(fake.met).toEqual([['I', true]]);
  });

  it('judges the routes again and counts the device as lost when its endpoint leaves', () => {
    const { lost, reached } = setup();
    fake.hooks.onLost('I');
    expect(reached).toEqual(['I']);
    expect(lost).toEqual(['I']);
  });

  it('has no iroh route, and no card, without relays', () => {
    const routes = new FrameRoutes(
      { onFrame: () => {}, onReach: () => {}, onLost: () => {}, note: () => {} },
      [],
    );
    expect(routes.card).toBeUndefined();
    expect(routes.reaches('I')).toBe(false);
  });
});
