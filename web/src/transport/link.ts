/**
 * One session over two routes. The encrypted relay is there from the start; a direct WebRTC link takes
 * over when it opens, and the relay takes back over if it drops. Whoever sends picks the route; the
 * other side listens on both.
 */

/** The part of RTCDataChannel (or its relay stand-in) that sending needs. */
export interface Pipe {
  readonly readyState: string;
  readonly bufferedAmount: number;
  send(data: never): void;
  addEventListener(type: string, f: () => void): void;
  removeEventListener(type: string, f: () => void): void;
}

/** File bytes get their own channel, so they never queue behind chat. */
export interface Pipes {
  ctrl: Pipe;
  data: Pipe;
}

export type RouteName = 'direct' | 'relay';

/** Thrown when the route changed under a transfer: start the attempt again on the new one. */
export const REROUTED = 'rerouted';

/** Control messages kept to say again on a new route. Far more than can ever be in flight. */
export const HISTORY = 256;

export class Link {
  /** Goes up every time a route in use is left. A transfer started before that must start again. */
  epoch = 0;
  private direct?: Pipes;
  private relay?: Pipes;
  private used?: Pipes;
  private history: string[] = [];

  constructor(
    /** False with "Direct only" on (or when there is no server to relay through). */
    private relayAllowed: () => boolean,
    private onChange: (route: RouteName | undefined) => void,
  ) {}

  get route(): RouteName | undefined {
    return !this.used ? undefined : this.used === this.direct ? 'direct' : 'relay';
  }

  get data(): Pipe | undefined {
    return this.used?.data;
  }

  get hasRelay() {
    return !!this.relay && this.relayAllowed();
  }

  setRelay(p: Pipes) {
    this.relay = p;
    this.update();
  }

  /** Pass the channels while the direct link is usable, `undefined` when it isn't. */
  setDirect(p: Pipes | undefined) {
    this.direct = p;
    this.update();
  }

  /** Picks the route again (also call it when "Direct only" changes). */
  update() {
    const next = this.direct ?? (this.relayAllowed() ? this.relay : undefined);
    if (next === this.used) return;
    if (this.used) this.epoch++;
    this.used = next;
    // Anything sent on the old route may not have arrived. Say it all again, in order: the receiver's
    // message counters drop what it already has.
    if (next) for (const m of this.history) put(next.ctrl, m);
    this.onChange(this.route);
  }

  /** A sealed control message. With no route yet it waits for one. */
  sendCtrl(wire: string) {
    this.history.push(wire);
    if (this.history.length > HISTORY) this.history.shift();
    if (this.used) put(this.used.ctrl, wire);
  }

  /** A sealed chunk of a file. */
  sendData(bytes: Uint8Array) {
    if (!this.used || !put(this.used.data, bytes)) throw new Error(REROUTED);
  }
}

function put(pipe: Pipe, data: string | Uint8Array): boolean {
  if (pipe.readyState !== 'open') return false;
  try {
    pipe.send(data as never);
    return true;
  } catch {
    return false; // closing under us: the route change that follows says it again
  }
}
