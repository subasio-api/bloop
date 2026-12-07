import { describe, expect, it } from 'vitest';
import { HISTORY, Link, REROUTED, type Pipes, type RouteName } from './link.ts';

function pipe() {
  const sent: unknown[] = [];
  return {
    sent,
    readyState: 'open',
    bufferedAmount: 0,
    send: (d: unknown) => void sent.push(d),
    addEventListener: () => {},
    removeEventListener: () => {},
  };
}
const pipes = () => {
  const ctrl = pipe();
  const data = pipe();
  return { ctrl, data, p: { ctrl, data } as Pipes };
};

function setup(allowed = { relay: true }) {
  const changes: (RouteName | undefined)[] = [];
  const link = new Link(
    () => allowed.relay,
    (r) => changes.push(r),
  );
  return { link, changes, allowed };
}

describe('Link', () => {
  it('uses the relay first and moves to the direct link when it opens', () => {
    const { link, changes } = setup();
    const relay = pipes();
    const direct = pipes();
    link.setRelay(relay.p);
    link.sendCtrl('a');
    expect(link.route).toBe('relay');
    expect(link.epoch).toBe(0);

    link.setDirect(direct.p);
    link.sendCtrl('b');
    expect(link.route).toBe('direct');
    expect(link.epoch).toBe(1);
    // Everything said before is said again on the new route, in order.
    expect(direct.ctrl.sent).toEqual(['a', 'b']);
    expect(relay.ctrl.sent).toEqual(['a']);
    expect(changes).toEqual(['relay', 'direct']);
  });

  it('falls back to the relay and repeats what the dead direct link may have lost', () => {
    const { link } = setup();
    const relay = pipes();
    const direct = pipes();
    link.setRelay(relay.p);
    link.setDirect(direct.p);
    link.sendCtrl('lost?');
    link.setDirect(undefined);
    expect(link.route).toBe('relay');
    expect(link.epoch).toBe(2);
    expect(relay.ctrl.sent).toEqual(['lost?']);
    link.sendData(Uint8Array.of(1));
    expect(relay.data.sent).toHaveLength(1);
  });

  it('holds messages until there is a route', () => {
    const { link } = setup({ relay: false });
    const direct = pipes();
    link.setRelay(pipes().p);
    link.sendCtrl('hello');
    expect(link.route).toBeUndefined();
    expect(() => link.sendData(Uint8Array.of(1))).toThrow(REROUTED);
    link.setDirect(direct.p);
    expect(direct.ctrl.sent).toEqual(['hello']);
    expect(link.epoch).toBe(0);
  });

  it('stops using the relay when "Direct only" is turned on', () => {
    const { link, allowed } = setup();
    link.setRelay(pipes().p);
    expect(link.hasRelay).toBe(true);
    allowed.relay = false;
    link.update();
    expect(link.route).toBeUndefined();
    expect(link.hasRelay).toBe(false);
    expect(link.epoch).toBe(1);
  });

  it('keeps only a limited history', () => {
    const { link } = setup();
    const relay = pipes();
    const direct = pipes();
    link.setRelay(relay.p);
    for (let i = 0; i < HISTORY + 5; i++) link.sendCtrl(String(i));
    link.setDirect(direct.p);
    expect(direct.ctrl.sent).toHaveLength(HISTORY);
    expect(direct.ctrl.sent[0]).toBe('5');
  });
});
