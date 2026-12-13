/**
 * The browser's storage estimate, asked at most once in a while. Asking costs a round trip to the
 * storage worker and, in Firefox, about a tenth of a second, and a hundred small files arriving
 * together each asked. Usage changes slowly and the files still to come are counted by the caller,
 * so a few seconds old is fine.
 */
export interface Estimate {
  quota: number;
  usage: number;
}

export const QUOTA_FRESH_MS = 3000;

export function cachedQuota(
  ask: () => Promise<Estimate>,
  now: () => number = Date.now,
): () => Promise<Estimate | null> {
  let last: { at: number; asked: Promise<Estimate | null> } | undefined;
  return () => {
    if (!last || now() - last.at >= QUOTA_FRESH_MS) {
      // A failed estimate is not kept: the next file asks again.
      const asked = ask().catch(() => null);
      const mine = { at: now(), asked };
      last = mine;
      void asked.then((e) => {
        if (!e && last === mine) last = undefined;
      });
    }
    return last.asked;
  };
}
