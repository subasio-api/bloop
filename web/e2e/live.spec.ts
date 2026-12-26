// Merging pushed job updates with whole snapshots. Plain functions, so no
// window or Tauri is needed.
import { expect, test } from "@playwright/test";
import { applySnapshot, applyTick } from "../../ui/live.ts";

type Job = { id: string; state: string; done: number; files?: string[] };
const job = (state: string, done: number, extra = {}): Job => ({
  id: "a",
  state,
  done,
  ...extra,
});

test("a tick moves the numbers and keeps what only a snapshot has", () => {
  const now = { seq: 1, jobs: [job("Transferring", 1, { files: ["f"] })] };
  const got = applyTick(now, { seq: 2, jobs: [job("Transferring", 5)] });
  expect(got.refresh).toBe(false);
  expect(got.next.jobs).toEqual([job("Transferring", 5, { files: ["f"] })]);
});

test("a tick never changes a state: it asks for a snapshot instead", () => {
  const now = { seq: 1, jobs: [job("Transferring", 1)] };
  for (const jobs of [
    [job("Complete", 9)],
    [],
    [job("Transferring", 2), { ...job("Request", 0), id: "b" }],
  ]) {
    const got = applyTick(now, { seq: 2, jobs });
    expect(got.refresh).toBe(true);
    expect(got.next.jobs[0].state).toBe("Transferring");
  }
});

test("a stale tick is ignored", () => {
  const now = { seq: 7, jobs: [job("Paused", 8)] };
  const got = applyTick(now, { seq: 6, jobs: [job("Transferring", 3)] });
  expect(got).toEqual({ next: now, refresh: false });
});

test("a snapshot read before the latest tick cannot take progress back", () => {
  const now = { seq: 9, jobs: [job("Transferring", 80)] };
  const late = { seq: 8, jobs: [job("Transferring", 50)] };
  expect(applySnapshot(now, late).jobs[0].done).toBe(80);
  // Its states still count.
  const paused = { seq: 8, jobs: [job("Paused", 50)] };
  expect(applySnapshot(now, paused).jobs[0]).toEqual(job("Paused", 50));
  // A newer one replaces everything.
  const next = { seq: 10, jobs: [job("Transferring", 90)] };
  expect(applySnapshot(now, next)).toBe(next);
});
