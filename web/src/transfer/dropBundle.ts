import type { FileOffer } from '../lib/transfer.ts';

/**
 * Drop bundles: the files of one drop (two or more picked or dropped together) carry the same
 * `bundleId` and the drop's `count` in their offers. The receiver shows them as one card and answers
 * them as one: Accept all, Decline, or Always accept. Pure, so it is tested without a room.
 */

export interface Bundle {
  id: string;
  count: number;
}

/** Most files one drop may say it has: a bigger count is not a bundle (it is shown file by file). */
export const MAX_BUNDLE = 100_000;

/** A new bundle for `n` files, or undefined for a single file. */
export const newBundle = (n: number, newId: () => string = () => crypto.randomUUID()): Bundle | undefined =>
  n > 1 ? { id: newId(), count: n } : undefined;

/** The offer's fields for a bundle. */
export const bundleFields = (b: Bundle | undefined): Pick<FileOffer, 'bundleId' | 'count'> =>
  b ? { bundleId: b.id, count: b.count } : {};

/** The bundle an offer is in, if it says so properly (a short id, a whole count from 2 up). */
export function bundleOf(m: Pick<FileOffer, 'bundleId' | 'count'>): Bundle | undefined {
  const { bundleId: id, count } = m;
  if (typeof id !== 'string' || !id || id.length > 64) return undefined;
  if (typeof count !== 'number' || !Number.isInteger(count) || count < 2 || count > MAX_BUNDLE) return undefined;
  return { id, count };
}

/** The receiver's answer for whole drops, per sending device: later files follow it. */
export class BundleAnswers {
  private answers = new Map<string, boolean>();

  private static key = (from: string, id: string) => `${from}\n${id}`;

  set(from: string, id: string, accept: boolean) {
    this.answers.set(BundleAnswers.key(from, id), accept);
  }

  /** True (accepted), false (declined), or undefined (not answered, or not in a bundle). */
  get(from: string, m: Pick<FileOffer, 'bundleId' | 'count'>): boolean | undefined {
    const b = bundleOf(m);
    return b ? this.answers.get(BundleAnswers.key(from, b.id)) : undefined;
  }
}
