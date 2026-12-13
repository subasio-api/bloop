import { describe, expect, it } from 'vitest';
import { Gate } from './gate.ts';

const later = () => new Promise<void>((r) => setTimeout(r, 0));

describe('Gate', () => {
  it('never runs more than its limit at once, and keeps the order of arrival', async () => {
    const gate = new Gate(3);
    let now = 0;
    let most = 0;
    const started: number[] = [];
    await Promise.all(
      Array.from({ length: 10 }, (_, i) =>
        gate.run(async () => {
          started.push(i);
          most = Math.max(most, ++now);
          await later();
          now--;
        }),
      ),
    );
    expect(most).toBe(3);
    expect(started).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
  });

  it('gives its place back when a job throws, and passes the result on', async () => {
    const gate = new Gate(1);
    const failing = gate.run(async () => {
      throw new Error('no');
    });
    const after = gate.run(async () => 'ok');
    await expect(failing).rejects.toThrow('no');
    await expect(after).resolves.toBe('ok');
    await expect(gate.run(async () => 7)).resolves.toBe(7);
  });
});
