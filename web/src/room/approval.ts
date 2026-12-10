import type { Device } from '../lib/people.ts';
import { alertMe } from './alert.ts';

/** Offers from one sender that arrive within this long are one notification ("wants to send you 3 files"). */
export const BATCH_MS = 700;

type Send = (device: Device, firstName: string, count: number) => void;

/**
 * Files that wait for an Accept come in one offer each. This turns a burst from the same device
 * into a single note with the number of files, so ten files are one notification, not ten.
 */
export class ApprovalBatch {
  private waiting = new Map<string, { device: Device; first: string; count: number; timer: number }>();

  constructor(
    private readonly send: Send,
    private readonly wait: (fn: () => void, ms: number) => number = (fn, ms) =>
      setTimeout(fn, ms) as unknown as number,
    private readonly stop: (timer: number) => void = (t) => clearTimeout(t),
  ) {}

  /** One more file offered by `device`. */
  add(device: Device, name: string) {
    const open = this.waiting.get(device.key);
    if (open) {
      open.count++;
      this.stop(open.timer);
      open.timer = this.wait(() => this.flush(device.key), BATCH_MS);
      return;
    }
    const timer = this.wait(() => this.flush(device.key), BATCH_MS);
    this.waiting.set(device.key, { device, first: name, count: 1, timer });
  }

  private flush(key: string) {
    const open = this.waiting.get(key);
    this.waiting.delete(key);
    if (open) this.send(open.device, open.first, open.count);
  }
}

const batch = new ApprovalBatch((device, name, count) => alertMe('approval', device, name, count));

/** A file is waiting for this person's Accept or Decline. */
export const askedAbout = (device: Device, name: string) => batch.add(device, name);
