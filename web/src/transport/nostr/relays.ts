import { isValidEvent, type NostrEvent } from './event.ts';

/** NIP-01 subscription filter (only the fields used here). */
export interface Filter {
  kinds: number[];
  '#d'?: string[];
  authors?: string[];
  since?: number;
}

export interface PoolHooks {
  /** A valid, signed event, once, however many relays sent it. */
  onEvent(e: NostrEvent): void;
  /** How many relays are connected changed. */
  onCount(open: number): void;
  /**
   * Only events published while subscribed: what a relay sends before its EOSE is what it had stored
   * (an addressable kind keeps each author's newest event) and is dropped. Room signaling is live only.
   */
  liveOnly?: boolean;
}

const MAX_BACKOFF_MS = 30_000;
/** Event ids remembered to drop the copies other relays send. */
const SEEN = 1024;
/** Events kept for relays that connect later. */
const QUEUE = 256;
/**
 * A relay that connects (or comes back) gets what was published this long before, besides what no
 * relay got: a room's first messages often leave while one relay is open, and that one may refuse
 * them (rate limits) or drop. Receivers drop the copies (by id), and readers live only: ~ `since`.
 */
const RESEND_MS = 30_000;

/** One WebSocket per public relay, reconnecting by itself; every event goes to all of them. */
export class RelayPool {
  private sockets = new Map<string, WebSocket>();
  private backoff = new Map<string, number>();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private seen = new Set<string>();
  /** Sockets whose relay has said EOSE for the current subscription: what they send now is live. */
  private live = new WeakSet<WebSocket>();
  /** What was published lately, and whether any relay has had it yet. */
  private recent: { frame: string; at: number; sent: boolean }[] = [];
  private closed = false;
  private readonly sub = `b${Math.random().toString(36).slice(2, 10)}`;

  constructor(
    private readonly urls: string[],
    private readonly filter: () => Filter,
    private readonly hooks: PoolHooks,
  ) {
    for (const url of urls) this.open(url);
  }

  get openCount() {
    return [...this.sockets.values()].filter((s) => s.readyState === WebSocket.OPEN).length;
  }

  /** Bytes still waiting to leave, over every relay. */
  get backlog() {
    let n = 0;
    for (const s of this.sockets.values()) n += s.bufferedAmount;
    return n;
  }

  publish(e: NostrEvent) {
    const frame = JSON.stringify(['EVENT', e]);
    this.seen.add(e.id);
    let sent = false;
    for (const s of this.sockets.values()) {
      if (s.readyState !== WebSocket.OPEN) continue;
      s.send(frame);
      sent = true;
    }
    this.prune(Date.now());
    if (this.recent.push({ frame, at: Date.now(), sent }) > QUEUE) this.recent.shift();
  }

  /** Forget what every relay may have had by now: sent, and older than `RESEND_MS`. */
  private prune(now: number) {
    this.recent = this.recent.filter((r) => !r.sent || now - r.at < RESEND_MS);
  }

  /** Ask every connected relay again, with the filter as it is now (the list of authors changed). */
  resubscribe() {
    for (const s of this.sockets.values()) if (s.readyState === WebSocket.OPEN) this.subscribe(s);
  }

  private subscribe(ws: WebSocket) {
    this.live.delete(ws);
    ws.send(JSON.stringify(['REQ', this.sub, this.filter()]));
  }

  /** Try every disconnected relay now. */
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
    for (const s of this.sockets.values()) s.close();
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
      this.subscribe(ws);
      this.prune(Date.now());
      for (const r of this.recent) {
        ws.send(r.frame);
        r.sent = true;
      }
      this.hooks.onCount(this.openCount);
    };
    ws.onmessage = (m) => this.onMessage(ws, m.data);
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

  private onMessage(ws: WebSocket, data: unknown) {
    if (typeof data !== 'string') return;
    let msg: unknown;
    try {
      msg = JSON.parse(data);
    } catch {
      return;
    }
    if (!Array.isArray(msg) || msg[1] !== this.sub) return;
    if (msg[0] === 'EOSE') this.live.add(ws);
    // Only events for our subscription; OK, NOTICE and CLOSED change nothing here.
    if (msg[0] !== 'EVENT' || (this.hooks.liveOnly && !this.live.has(ws))) return;
    const e = msg[2];
    if (!isValidEvent(e) || this.seen.has(e.id)) return;
    this.seen.add(e.id);
    if (this.seen.size > SEEN) this.seen.delete(this.seen.values().next().value!);
    this.hooks.onEvent(e);
  }
}
