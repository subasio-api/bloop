/**
 * At most `limit` jobs at once; the rest wait their turn, first come first served. A job that
 * throws gives its place back. Pure: no timers, no browser.
 */
export class Gate {
  private running = 0;
  private waiting: (() => void)[] = [];

  constructor(private readonly limit: number) {}

  /** Runs `job` when there is room for it. */
  async run<T>(job: () => Promise<T>): Promise<T> {
    if (this.running >= this.limit) await new Promise<void>((go) => this.waiting.push(go));
    else this.running++;
    try {
      return await job();
    } finally {
      // Hand the place straight to the next in line, so `running` never dips below what is going.
      const next = this.waiting.shift();
      if (next) next();
      else this.running--;
    }
  }
}
