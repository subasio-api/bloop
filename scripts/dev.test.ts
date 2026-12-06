import net from 'node:net';
import { describe, expect, it } from 'vitest';
// @ts-expect-error plain .mjs script, no types
import { freePort, isBusy } from './dev.mjs';

const listen = (port = 0) =>
  new Promise<net.Server>((resolve) => {
    const s = net.createServer().listen(port, '127.0.0.1', () => resolve(s));
  });

describe('dev port detection', () => {
  it('sees a busy port and skips to the next free one', async () => {
    const a = await listen();
    const port = (a.address() as net.AddressInfo).port;
    expect(await isBusy(port)).toBe(true);
    const next = await freePort(port);
    expect(next).toBeGreaterThan(port);
    expect(await isBusy(next)).toBe(false);
    a.close();
  });

  it('fails loudly when nothing is free in range', async () => {
    const a = await listen();
    const port = (a.address() as net.AddressInfo).port;
    await expect(freePort(port, 1)).rejects.toThrow(/No free port/);
    a.close();
  });
});
