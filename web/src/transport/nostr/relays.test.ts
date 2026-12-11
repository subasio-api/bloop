import { afterEach, describe, expect, it, vi } from 'vitest';
import { NostrKey, ROOM_KIND } from './event.ts';
import { RelayPool } from './relays.ts';

/** A stand-in WebSocket: what the pool sent, and a way to play the relay's side. */
class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 0;
  bufferedAmount = 0;
  sent: string[] = [];
  onopen?: () => void;
  onmessage?: (m: { data: string }) => void;
  onclose?: () => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  send(s: string) {
    this.sent.push(s);
  }
  close() {}
  open() {
    this.readyState = 1;
    this.onopen?.();
  }
  relay(...msg: unknown[]) {
    this.onmessage?.({ data: JSON.stringify(msg) });
  }
  get sub() {
    return JSON.parse(this.sent.find((s) => s.startsWith('["REQ"'))!)[1] as string;
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
  FakeSocket.all = [];
});

const pool = (liveOnly: boolean, got: unknown[]) => {
  vi.stubGlobal('WebSocket', FakeSocket);
  const p = new RelayPool(['ws://r'], () => ({ kinds: [ROOM_KIND] }), {
    onEvent: (e) => got.push(e.content),
    onCount: () => {},
    liveOnly,
  });
  const ws = FakeSocket.all[0];
  ws.open();
  return { p, ws };
};

describe('relay pool', () => {
  const key = new NostrKey();

  it('live only: what a relay had stored (before its EOSE) is dropped, what comes after is passed on', () => {
    const got: unknown[] = [];
    const { ws } = pool(true, got);
    ws.relay('EVENT', ws.sub, key.sign(ROOM_KIND, [], 'stored'));
    ws.relay('EOSE', ws.sub);
    ws.relay('EVENT', ws.sub, key.sign(ROOM_KIND, [], 'live'));
    expect(got).toEqual(['live']);
  });

  it('live only: subscribing again starts over until the next EOSE', () => {
    const got: unknown[] = [];
    const { p, ws } = pool(true, got);
    ws.relay('EOSE', ws.sub);
    p.resubscribe();
    ws.relay('EVENT', ws.sub, key.sign(ROOM_KIND, [], 'stored again'));
    ws.relay('EOSE', ws.sub);
    ws.relay('EVENT', ws.sub, key.sign(ROOM_KIND, [], 'live'));
    expect(got).toEqual(['live']);
  });

  it('otherwise stored events count too (presence reads what relays kept)', () => {
    const got: unknown[] = [];
    const { ws } = pool(false, got);
    ws.relay('EVENT', ws.sub, key.sign(ROOM_KIND, [], 'stored'));
    ws.relay('EOSE', ws.sub);
    expect(got).toEqual(['stored']);
  });

  it('a relay that connects later gets what was published lately, and what no relay had at all', () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal('WebSocket', FakeSocket);
      const p = new RelayPool(['ws://a', 'ws://b', 'ws://c'], () => ({ kinds: [ROOM_KIND] }), {
        onEvent: () => {},
        onCount: () => {},
      });
      const [a, b, c] = FakeSocket.all;
      const events = (ws: FakeSocket) =>
        ws.sent.filter((s) => s.startsWith('["EVENT"')).map((s) => JSON.parse(s)[1].content as string);
      p.publish(key.sign(ROOM_KIND, [], 'before any'));
      a.open();
      p.publish(key.sign(ROOM_KIND, [], 'old'));
      vi.advanceTimersByTime(31_000);
      p.publish(key.sign(ROOM_KIND, [], 'hello'));
      b.open();
      expect(events(a)).toEqual(['before any', 'old', 'hello']);
      // Not 'old': every relay open then had it more than 30 s ago.
      expect(events(b)).toEqual(['hello']);
      vi.advanceTimersByTime(31_000);
      c.open();
      expect(events(c)).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });
});
