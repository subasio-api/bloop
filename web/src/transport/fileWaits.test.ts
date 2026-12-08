import { describe, expect, it } from 'vitest';
import type { Ctrl } from './ctrl.ts';
import { FileWaits } from './fileWaits.ts';
import { REROUTED } from './link.ts';

const accept: Ctrl = { t: 'accept', id: 'f1', offset: 0 };
const ok: Ctrl = { t: 'ok', id: 'f1' };
const bad: Ctrl = { t: 'bad', id: 'f1' };

function make() {
  const rerouted = new Set<() => void>();
  const reroute = () => [...rerouted].forEach((f) => f());
  return { waits: new FileWaits(rerouted), rerouted, reroute };
}

describe('FileWaits', () => {
  it('hands an answer to whoever waits for it', async () => {
    const { waits, rerouted } = make();
    const p = waits.wait('f1', 'accept');
    waits.resolve('f1', 'accept', accept);
    await expect(p).resolves.toBe(accept);
    expect(rerouted.size).toBe(0);
  });

  it('keeps an answer that came before anyone waited', async () => {
    const { waits } = make();
    waits.resolve('f1', 'result', ok);
    expect(waits.hasEarly('f1', 'result')).toBe(true);
    await expect(waits.wait('f1', 'result')).resolves.toBe(ok);
    expect(waits.hasEarly('f1', 'result')).toBe(false);
  });

  it('takes a result while waiting for accept as a refusal', async () => {
    const { waits } = make();
    const p = waits.wait('f1', 'accept');
    waits.resolve('f1', 'result', bad);
    await expect(p).resolves.toBe(bad);
    expect(waits.hasEarly('f1', 'result')).toBe(false);
  });

  it('forgets early answers when the file is offered again', () => {
    const { waits } = make();
    waits.resolve('f1', 'accept', accept);
    waits.resolve('f1', 'result', ok);
    waits.forget('f1');
    expect(waits.hasEarly('f1', 'accept')).toBe(false);
    expect(waits.hasEarly('f1', 'result')).toBe(false);
  });

  it('ends a wait when the route changes, and a later answer is kept', async () => {
    const { waits, reroute, rerouted } = make();
    const p = waits.wait('f1', 'accept');
    reroute();
    await expect(p).rejects.toThrow(REROUTED);
    expect(rerouted.size).toBe(0);
    waits.resolve('f1', 'accept', accept);
    expect(waits.hasEarly('f1', 'accept')).toBe(true);
  });

  it('ends every wait on close, and refuses new ones', async () => {
    const { waits } = make();
    const p = waits.wait('f1', 'accept');
    waits.close();
    await expect(p).rejects.toThrow('closed');
    await expect(waits.wait('f2', 'result')).rejects.toThrow('closed');
  });
});
