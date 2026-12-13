import { describe, expect, it, vi } from 'vitest';
import { cachedQuota, QUOTA_FRESH_MS } from './quotaCache.ts';

describe('cachedQuota', () => {
  it('asks once for files that arrive together, and again once it is stale', async () => {
    let t = 0;
    const ask = vi.fn(async () => ({ quota: 100, usage: t }));
    const quota = cachedQuota(ask, () => t);
    expect(await Promise.all([quota(), quota(), quota()])).toEqual([
      { quota: 100, usage: 0 },
      { quota: 100, usage: 0 },
      { quota: 100, usage: 0 },
    ]);
    expect(ask).toHaveBeenCalledTimes(1);
    t = QUOTA_FRESH_MS - 1;
    await quota();
    expect(ask).toHaveBeenCalledTimes(1);
    t = QUOTA_FRESH_MS;
    expect(await quota()).toEqual({ quota: 100, usage: QUOTA_FRESH_MS });
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('does not keep a failed estimate', async () => {
    const ask = vi
      .fn<() => Promise<{ quota: number; usage: number }>>()
      .mockRejectedValueOnce(new Error('no'))
      .mockResolvedValue({ quota: 5, usage: 1 });
    const quota = cachedQuota(ask, () => 0);
    expect(await quota()).toBeNull();
    await Promise.resolve();
    expect(await quota()).toEqual({ quota: 5, usage: 1 });
    expect(ask).toHaveBeenCalledTimes(2);
  });
});
