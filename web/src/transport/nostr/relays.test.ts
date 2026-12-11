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
});
