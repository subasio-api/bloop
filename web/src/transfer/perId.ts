/**
 * Jobs started in the background, one after another for the same id and side by side for different
 * ones. Taking a file waits on storage, so the messages behind its offer must not wait with it; but
 * two offers of one file (the route changed) and the cancel that follows must stay in order.
 */
export class PerId {
  private tails = new Map<string, Promise<void>>();

  /** Runs `job` after the earlier ones for `id`; a failure is reported, never thrown. */
  start(id: string, job: () => Promise<unknown>, failed: (e: unknown) => void) {
    const next = (this.tails.get(id) ?? Promise.resolve())
      .then(job)
      .then(() => undefined, failed)
      .finally(() => {
        if (this.tails.get(id) === next) this.tails.delete(id);
      });
    this.tails.set(id, next);
  }

  /** Resolves once the jobs started so far for `id` are over. */
  async settled(id: string) {
    await this.tails.get(id);
  }
}
