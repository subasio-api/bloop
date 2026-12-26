// Keeping the job list current from two sources: whole snapshots, which are
// asked for, and ticks, which the app pushes as bytes move. Both carry `seq`
// from one counter. A tick only moves numbers on a job whose state the screen
// already knows; anything else is a reason to ask for a new snapshot.

export type LiveJob = { id: string; state: string };
export type Live<J extends LiveJob> = { seq?: number; jobs: J[] };
export type Tick<J extends LiveJob> = {
  seq: number;
  jobs: (LiveJob & Partial<J>)[];
};

/** The screen after a tick, and whether a snapshot is needed. */
export function applyTick<J extends LiveJob, S extends Live<J>>(
  now: S,
  tick: Tick<J>,
): { next: S; refresh: boolean } {
  if (tick.seq <= (now.seq ?? 0)) return { next: now, refresh: false };
  const fresh = new Map(tick.jobs.map((j) => [j.id, j]));
  let refresh = fresh.size !== now.jobs.length;
  const jobs = now.jobs.map((old) => {
    const j = fresh.get(old.id);
    if (!j || j.state !== old.state) {
      refresh = true;
      return old;
    }
    // Keys only a snapshot has, such as file lists and notes, are kept.
    return { ...old, ...j };
  });
  return { next: { ...now, seq: tick.seq, jobs }, refresh };
}

/** A snapshot that has just arrived. One read before the latest tick keeps the
 *  newer numbers for jobs still in the same state; its states always count. */
export function applySnapshot<J extends LiveJob, S extends Live<J>>(
  now: S | undefined,
  snap: S,
): S {
  if (!now || (snap.seq ?? 0) >= (now.seq ?? 0)) return snap;
  const known = new Map(now.jobs.map((j) => [j.id, j]));
  return {
    ...snap,
    seq: now.seq,
    jobs: snap.jobs.map((j) => {
      const newer = known.get(j.id);
      return newer && newer.state === j.state ? { ...j, ...newer } : j;
    }),
  };
}
