/** What a WebSocket tracker forwards: an offer or an answer from one peer, with what it carries. */
export interface Forwarded {
  from: string;
  /** The `sdp` field, which here holds a sealed body, not a session description. */
  body: string;
}

export interface TrackerHooks {
  onMessage(m: Forwarded): void;
  /** How many trackers are connected changed. */
  onCount(open: number): void;
}

const MAX_BACKOFF_MS = 30_000;
/** Bodies remembered to drop the copies other trackers (or other offers) bring. */
const SEEN = 1024;

const randomId = () =>
  Array.from(
    crypto.getRandomValues(new Uint8Array(20)),
    (b) => 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'[b % 62],
  ).join('');

/**
 * WebSocket (WebTorrent) trackers as a message board. A tracker forwards an announce's offers to other
 * peers in the swarm and an answer to the peer it names, so offers reach peers we don't know yet
 * and answers reach one we do. Both carry a sealed body in the `sdp` field, shaped like a real offer
 * or answer so public trackers pass it on.
 */
export class TrackerPool {
  /** Our id in every swarm, for this session only. */
  readonly peerId = randomId();
  private sockets = new Map<string, WebSocket>();
  private backoff = new Map<string, number>();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private seen = new Set<string>();
  private closed = false;

  constructor(
    private readonly urls: string[],
    private readonly infoHash: string,
    private readonly hooks: TrackerHooks,
  ) {
    for (const url of urls) this.open(url);
  }

  get openCount() {
    return [...this.sockets.values()].filter((s) => s.readyState === WebSocket.OPEN).length;
  }

  get backlog() {
    let n = 0;
    for (const s of this.sockets.values()) n += s.bufferedAmount;
    return n;
  }

  /** Join (or stay in) the swarm, offering `body` to up to `count` peers in it. */
  announce(body: string, count: number) {
    const offers = Array.from({ length: count }, () => ({
      offer: { type: 'offer', sdp: body },
      offer_id: randomId(),
    }));
    this.toAll({ action: 'announce', numwant: count, offers });
  }

  /** `body` for one peer we have heard from. */
  answer(to: string, body: string) {
    this.toAll({
      action: 'announce',
      to_peer_id: to,
      answer: { type: 'answer', sdp: body },
      offer_id: randomId(),
    });
  }

  retry() {
    for (const url of this.urls) {
      const s = this.sockets.get(url);
      if (s && s.readyState <= WebSocket.OPEN) continue;
      clearTimeout(this.timers.get(url));
      this.backoff.delete(url);
      this.open(url);
    }
  }

  close() {
    this.closed = true;
    this.timers.forEach(clearTimeout);
    for (const s of this.sockets.values()) {
      if (s.readyState === WebSocket.OPEN) this.send(s, { action: 'announce', event: 'stopped' });
      s.close();
    }
  }

  private toAll(m: Record<string, unknown>) {
    for (const s of this.sockets.values()) if (s.readyState === WebSocket.OPEN) this.send(s, m);
  }

  private send(s: WebSocket, m: Record<string, unknown>) {
    s.send(
      JSON.stringify({
        ...m,
        info_hash: this.infoHash,
        peer_id: this.peerId,
        uploaded: 0,
        downloaded: 0,
      }),
    );
  }

  private open(url: string) {
    if (this.closed) return;
    let ws: WebSocket;
    try {
      ws = new WebSocket(url);
    } catch {
      return this.later(url);
    }
    this.sockets.set(url, ws);
    ws.onopen = () => {
      this.backoff.delete(url);
      // Into the swarm at once, so peers that arrive later can find us.
      this.send(ws, { action: 'announce', event: 'started', numwant: 0, offers: [] });
      this.hooks.onCount(this.openCount);
    };
    ws.onmessage = (m) => this.onMessage(m.data);
    ws.onclose = () => {
      if (this.sockets.get(url) !== ws) return;
      this.hooks.onCount(this.openCount);
      this.later(url);
    };
  }

  private later(url: string) {
    if (this.closed) return;
    const wait = Math.min((this.backoff.get(url) ?? 500) * 2, MAX_BACKOFF_MS);
    this.backoff.set(url, wait);
    this.timers.set(
      url,
      setTimeout(() => this.open(url), wait),
    );
  }

  private onMessage(data: unknown) {
    if (typeof data !== 'string') return;
    let m: Record<string, unknown>;
    try {
      m = JSON.parse(data);
    } catch {
      return;
    }
    if (!m || m.info_hash !== this.infoHash || typeof m.peer_id !== 'string') return;
    if (m.peer_id === this.peerId) return;
    const carried = (m.offer ?? m.answer) as { sdp?: unknown } | undefined;
    const body = carried?.sdp;
    if (typeof body !== 'string' || this.seen.has(body)) return;
    this.seen.add(body);
    if (this.seen.size > SEEN) this.seen.delete(this.seen.values().next().value!);
    this.hooks.onMessage({ from: m.peer_id, body });
  }
}
