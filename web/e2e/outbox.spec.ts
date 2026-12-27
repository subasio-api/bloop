// When the phone tries to hand over what waits, on a fake clock: at once for
// something new, less and less often for a computer that is away, and never when
// nothing waits.
import { expect, test } from "@playwright/test";
import { FIRST, Outbox, SLOWEST } from "../outbox.ts";

function rig(answers: string[]) {
  const real = { set: globalThis.setTimeout, clear: globalThis.clearTimeout };
  const timers = new Map<number, { ms: number; run: () => void }>();
  let next = 1;
  const g = globalThis as unknown as Record<string, unknown>;
  g.setTimeout = (run: () => void, ms: number) => {
    timers.set(next, { ms, run });
    return next++;
  };
  g.clearTimeout = (id: number) => void timers.delete(id);
  const r = { waits: true, tries: 0 };
  const settle = () => new Promise<void>((ok) => setImmediate(ok));
  const outbox = new Outbox({
    waiting: () => r.waits,
    hand: async () => {
      r.tries++;
      const a = answers.shift() ?? "away";
      if (a === "broken") throw new Error(a);
      return a;
    },
  });
  return Object.assign(r, {
    outbox,
    settle,
    waiting: () => [...timers.values()].map((t) => t.ms),
    async fire() {
      const [[id, t]] = timers;
      timers.delete(id);
      t.run();
      await settle();
    },
    restore() {
      g.setTimeout = real.set;
      g.clearTimeout = real.clear;
    },
  });
}

test("a computer that is away is tried less and less often, never not at all", async () => {
  const r = rig([]);
  try {
    r.outbox.kick("a");
    await r.settle();
    expect(r.tries).toBe(1);
    const waits: number[] = [];
    for (let i = 0; i < 8; i++) {
      expect(r.waiting()).toHaveLength(1);
      waits.push(r.waiting()[0]);
      await r.fire();
    }
    expect(waits.slice(0, 3)).toEqual([FIRST, 2 * FIRST, 4 * FIRST]);
    expect(waits.at(-1)).toBe(SLOWEST);
    // Something new, or the computer itself, is worth a try at once.
    r.outbox.shown("a");
    await r.settle();
    expect(r.tries).toBe(10);
    expect(r.waiting()).toEqual([FIRST]);
  } finally {
    r.outbox.end();
    r.restore();
  }
});

test("nothing waiting means no try and no timer; ending stops both", async () => {
  const r = rig(["broken"]);
  try {
    r.waits = false;
    r.outbox.kick("a");
    await r.settle();
    expect([r.tries, r.waiting()]).toEqual([0, []]);
    r.waits = true;
    r.outbox.kick("a");
    await r.settle();
    // A failure is tried again as well.
    expect(r.waiting()).toEqual([FIRST]);
    r.outbox.end();
    expect(r.waiting()).toEqual([]);
    r.outbox.kick("a");
    await r.settle();
    expect(r.tries).toBe(1);
  } finally {
    r.restore();
  }
});

test("a computer that said no is not asked again each time it shows itself", async () => {
  const r = rig(["refused"]);
  try {
    r.outbox.kick("a");
    await r.settle();
    r.outbox.shown("a");
    await r.settle();
    expect(r.tries).toBe(1);
    r.outbox.kick("a");
    await r.settle();
    expect(r.tries).toBe(2);
  } finally {
    r.outbox.end();
    r.restore();
  }
});
