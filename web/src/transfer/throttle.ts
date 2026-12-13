/**
 * Keeps a stream under a speed limit by spacing the pieces out: each piece may leave only once the
 * time its size takes at that speed has passed since the one before. Clock and waiting are given, so it
 * is tested without real time. A limit of 0 means none.
 */
export class Throttle {
  /** The moment the next piece may leave. */
  private free = 0;

  constructor(
    private readonly now: () => number = () => performance.now(),
    private readonly sleep: (ms: number) => Promise<void> = (ms) => new Promise((r) => setTimeout(r, ms)),
  ) {}

  /** Waits until `bytes` may go at `bytesPerSecond`. Returns at once with no limit. */
  async take(bytes: number, bytesPerSecond: number): Promise<void> {
    if (!(bytesPerSecond > 0)) {
      this.free = 0;
      return;
    }
    const t = this.now();
    // A pause (nothing sent for a while) is not saved up: the first piece after it goes at once, no burst.
    const start = Math.max(this.free, t);
    this.free = start + (bytes / bytesPerSecond) * 1000;
    if (start > t) await this.sleep(start - t);
  }
}
