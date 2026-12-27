// Offline check of the direct channel's cut-and-reconnect rule. Line runs in
// the test process against a stubbed RTCPeerConnection, data channel, engine
// and clock, so no socket, browser or real connection is involved.
import { expect, test } from "@playwright/test";
import { Line } from "../line.ts";

/* eslint-disable @typescript-eslint/no-explicit-any */
const g = globalThis as any;

function rig(seen?: () => void, hidden = false, over: object = {}, leads = true) {
  // A fake clock, so the backoff delay can be read and stepped exactly.
  let now = 0;
  let next = 1;
  const timers = new Map<number, { at: number; fn: () => void }>();
  const set = (fn: () => void, ms = 0) => {
    const id = next++;
    timers.set(id, { at: now + ms, fn });
    return id;
  };
  const delays: number[] = [];
  const saved = {
    setTimeout: g.setTimeout,
    clearTimeout: g.clearTimeout,
    window: g.window,
    document: g.document,
    RTCPeerConnection: g.RTCPeerConnection,
  };
  g.setTimeout = set;
  g.clearTimeout = (id: number) => void timers.delete(id);
  g.window = {
    setTimeout: (fn: () => void, ms: number) => {
      delays.push(ms);
      return set(fn, ms);
    },
  };
  const doc = { hidden: hidden };
  g.document = doc;

  const pcs: Pc[] = [];
  class Pc {
    connectionState = "new";
    iceGatheringState = "new";
    localDescription: { sdp: string } | null = null;
    closed = false;
    channel: any;
    onicegatheringstatechange: (() => void) | null = null;
    onconnectionstatechange: (() => void) | null = null;
    onicecandidate: ((e: any) => void) | null = null;
    constructor() {
      pcs.push(this);
    }
    createDataChannel() {
      this.channel = {
        readyState: "connecting",
        bufferedAmount: 0,
        send() {},
      };
      return this.channel;
    }
    async createOffer() {
      return { type: "offer", sdp: "offer" };
    }
    async setLocalDescription(d: { sdp: string }) {
      this.localDescription = d;
      this.iceGatheringState = "complete";
      this.onicegatheringstatechange?.();
    }
    ondatachannel: ((e: any) => void) | null = null;
    async setRemoteDescription() {}
    async createAnswer() {
      return { type: "answer", sdp: "ours" };
    }
    close() {
      this.closed = true;
    }
  }
  g.RTCPeerConnection = Pc;

  const engine = {
    freed: 0,
    channels: 0,
    details: async () => "answer",
    reach: async () => {},
    channel() {
      engine.channels++;
      return { received() {}, free: () => void engine.freed++ };
    },
  };
  Object.assign(engine, over);
  const states: string[] = [];
  const line = new Line(
    engine as any,
    { id: "d", name: "Mac", route: "r" },
    () => states.push(line.state),
    seen,
    leads,
  );
  return {
    line,
    doc,
    pcs,
    engine,
    states,
    delays,
    /** Let queued promises finish. */
    settle: () => new Promise<void>((done) => setImmediate(done)),
    /** Run every timer due within `ms`. */
    advance(ms: number) {
      now += ms;
      for (const [id, t] of [...timers])
        if (t.at <= now) {
          timers.delete(id);
          t.fn();
        }
    },
    restore() {
      Object.assign(g, saved);
    },
  };
}

test("a computer answering, or a channel opening, is noted as seen", async () => {
  let seen = 0;
  const r = rig(() => void seen++);
  try {
    await r.settle();
    // The relay answered with the computer's details: it is there.
    expect(seen).toBe(1);
    r.pcs[0].channel.readyState = "open";
    r.pcs[0].channel.onopen();
    expect(seen).toBe(2);
    expect(r.line.state).toBe("Direct");
  } finally {
    r.line.end();
    r.restore();
  }
});

test("cut drops an open channel once, then reconnects after the backoff", async () => {
  const r = rig();
  try {
    await r.settle();
    expect(r.pcs).toHaveLength(1);
    // Nothing is open yet, so there is nothing to cut.
    expect(r.line.cut()).toBe(false);
    expect(r.pcs[0].closed).toBe(false);

    r.pcs[0].channel.readyState = "open";
    r.pcs[0].channel.onopen();
    expect(r.line.state).toBe("Direct");

    expect(r.line.cut()).toBe(true);
    expect(r.pcs[0].closed).toBe(true);
    expect(r.engine.freed).toBe(1);
    expect(r.line.state).toBe("Looking");
    // Cutting again finds nothing open.
    expect(r.line.cut()).toBe(false);
    // The old channel closing later must not queue a second reconnect.
    r.pcs[0].channel.onclose();
    expect(r.delays).toEqual([300]);

    r.advance(299);
    await r.settle();
    expect(r.pcs).toHaveLength(1);
    r.advance(1);
    await r.settle();
    expect(r.pcs).toHaveLength(2);

    // The new channel opens and can be cut again, with the delay reset.
    r.pcs[1].channel.readyState = "open";
    r.pcs[1].channel.onopen();
    expect(r.line.state).toBe("Direct");
    expect(r.line.cut()).toBe(true);
    expect(r.delays).toEqual([300, 300]);
    r.advance(300);
    await r.settle();
    expect(r.pcs).toHaveLength(3);
  } finally {
    r.line.end();
    r.restore();
  }
});

test("a hidden page opens no connection until it is woken", async () => {
  const r = rig(undefined, true);
  try {
    await r.settle();
    expect(r.pcs).toHaveLength(0);
    r.doc.hidden = false;
    r.line.wake();
    await r.settle();
    expect(r.pcs).toHaveLength(1);
  } finally {
    r.line.end();
    r.restore();
  }
});

test("a channel still connecting after 15 s is dropped and retried", async () => {
  const r = rig();
  try {
    await r.settle();
    expect(r.pcs).toHaveLength(1);
    // The relay answered, so the computer is reachable by relay meanwhile.
    expect(r.line.state).toBe("Relay");
    r.advance(15000);
    expect(r.pcs[0].closed).toBe(true);
    expect(r.line.state).toBe("Relay");
    expect(r.delays).toEqual([300]);
    r.advance(300);
    await r.settle();
    expect(r.pcs).toHaveLength(2);
  } finally {
    r.line.end();
    r.restore();
  }
});

test("a computer reached through the owner's relay is not called slow", async () => {
  const asked: string[] = [];
  const r = rig(undefined, false, {
    via: (id: string) => {
      asked.push(id);
      return "Personal relay";
    },
  });
  try {
    await r.settle();
    expect(asked).toEqual(["d"]);
    expect(r.line.state).toBe("Personal relay");
    // The direct channel still wins once it opens.
    r.pcs[0].channel.readyState = "open";
    r.pcs[0].channel.onopen();
    expect(r.line.state).toBe("Direct");
  } finally {
    r.line.end();
    r.restore();
  }
});

test("a relay the engine does not call personal stays the slow relay", async () => {
  for (const via of [() => "Relay", () => "", () => "Direct", undefined]) {
    const r = rig(undefined, false, via ? { via } : {});
    try {
      await r.settle();
      expect(r.line.state).toBe("Relay");
    } finally {
      r.line.end();
      r.restore();
    }
  }
});

test("when signalling fails, the reach answer decides which relay is shown", async () => {
  const failing = async () => {
    throw new Error("no answer");
  };
  for (const [answer, shown] of [
    ["Personal relay", "Personal relay"],
    ["Relay", "Relay"],
    ["Direct", "Relay"],
    [undefined, "Relay"],
  ] as const) {
    const r = rig(undefined, false, {
      details: failing,
      reach: async () => answer,
    });
    try {
      await r.settle();
      await r.settle();
      expect(r.line.state).toBe(shown);
    } finally {
      r.line.end();
      r.restore();
    }
  }
  const away = rig(undefined, false, {
    details: failing,
    reach: failing,
  });
  try {
    await away.settle();
    await away.settle();
    expect(away.line.state).toBe("Away");
  } finally {
    away.line.end();
    away.restore();
  }
});

test("an ended line is not reconnected by a cut", async () => {
  const r = rig();
  try {
    await r.settle();
    r.pcs[0].channel.readyState = "open";
    r.pcs[0].channel.onopen();
    r.line.end();
    expect(r.line.cut()).toBe(false);
    r.advance(60000);
    await r.settle();
    expect(r.pcs).toHaveLength(1);
  } finally {
    r.restore();
  }
});

test("of two phones one opens the channel, and the other only answers", async () => {
  const r = rig(undefined, false, {}, false);
  try {
    await r.settle();
    // It looks whether the other is there, which wakes that one, and waits.
    expect(r.pcs).toHaveLength(0);
    expect(r.line.state).toBe("Relay");
    expect(await r.line.answer("offer")).toBe("ours");
    expect(r.pcs).toHaveLength(1);
    expect(r.engine.channels).toBe(0);
    // The channel comes from the other side, and may be open already.
    const first: any = { readyState: "open", bufferedAmount: 0, send() {} };
    r.pcs[0].ondatachannel!({ channel: first });
    expect(r.engine.channels).toBe(1);
    expect(r.line.state).toBe("Direct");
    // Asked again, the other side lost it: the old one makes room.
    await r.line.answer("offer");
    expect(r.pcs).toHaveLength(2);
    expect(r.pcs[0].closed).toBe(true);
    expect(r.engine.freed).toBe(1);
    // One that never opens does not stay.
    r.advance(20000);
    expect(r.pcs[1].closed).toBe(true);
    expect(r.engine.channels).toBe(1);
  } finally {
    r.line.end();
    r.restore();
  }
});

test("hearing from the other phone wakes the one that opens, and only now and then", async () => {
  const away = async () => {
    throw new Error("away");
  };
  const r = rig(undefined, false, { details: away, reach: away });
  try {
    await r.settle();
    await r.settle();
    expect(r.line.state).toBe("Away");
    Object.assign(r.engine, { details: async () => "answer" });
    r.line.here(50_000);
    await r.settle();
    expect(r.pcs).toHaveLength(2);
    expect(r.line.state).toBe("Relay");
    r.line.here(55_000);
    await r.settle();
    expect(r.pcs).toHaveLength(2);
  } finally {
    r.line.end();
    r.restore();
  }
});
