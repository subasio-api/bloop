import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Direct, restartWait, type DirectHooks } from './direct.ts';

/** Just enough of RTCPeerConnection: records offers, and never connects. */
class FakePc {
  static made: FakePc[] = [];
  connectionState = 'new';
  offers: boolean[] = [];
  closed = false;
  onicecandidate = null;
  oniceconnectionstatechange = null;
  onicegatheringstatechange = null;
  onconnectionstatechange = null;
  constructor() {
    FakePc.made.push(this);
  }
  createDataChannel() {
    return { readyState: 'connecting', binaryType: '', bufferedAmountLowThreshold: 0 };
  }
  async createOffer(o: { iceRestart?: boolean }) {
    this.offers.push(!!o.iceRestart);
    return { type: 'offer', sdp: 'v=0' };
  }
  async setLocalDescription() {}
  close() {
    this.closed = true;
  }
}

const hooks = (offers: boolean): DirectHooks => ({
  offers,
  sendSdp: async () => {},
  sendCandidate: () => {},
  onUp: () => {},
  onDown: () => {},
  onCtrl: () => {},
  onData: () => {},
  note: () => {},
});

beforeEach(() => {
  vi.useFakeTimers();
  FakePc.made = [];
  vi.stubGlobal('RTCPeerConnection', FakePc);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('Direct', () => {
  it('waits longer between looks, then every 3 minutes', () => {
    expect([0, 1, 2, 3, 4, 5, 50].map(restartWait)).toEqual([8000, 20_000, 45_000, 90_000, 180_000, 180_000, 180_000]);
  });

  it('keeps looking for a direct path for as long as the session lasts, not just three times', async () => {
    const d = new Direct([], hooks(true), true);
    const pc = FakePc.made[0];
    await vi.advanceTimersByTimeAsync(8000 + 20_000 + 45_000 - 1);
    expect(pc.offers).toEqual([true, true]);
    await vi.advanceTimersByTimeAsync(1);
    expect(pc.offers).toHaveLength(3);
    // Then 90 s, then every 3 minutes: an hour in, it is still looking.
    await vi.advanceTimersByTimeAsync(60 * 60_000);
    expect(pc.offers.length).toBeGreaterThan(20);
    expect(pc.offers.every(Boolean)).toBe(true);
    d.close();
    const n = pc.offers.length;
    await vi.advanceTimersByTimeAsync(60 * 60_000);
    expect(pc.offers.length).toBe(n);
    expect(d.isClosed).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('leaves restarts to the offering side, and to links that can trade descriptions', async () => {
    new Direct([], hooks(false), true);
    new Direct([], hooks(true), false);
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(FakePc.made.map((pc) => pc.offers.length)).toEqual([0, 0]);
  });
});
