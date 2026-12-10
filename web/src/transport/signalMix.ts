import type { ClientMsg, ServerMsg } from '@bloop/shared';

type ErrorCode = Extract<ServerMsg, { t: 'error' }>['code'];

/** One signaling backend in the mix: the Worker, Nostr relays or trackers. */
export interface MixBackend {
  /** Names its part of the host token, so it must not change between versions. */
  name: string;
  /** Carries relay frames (only the Worker). */
  frames: boolean;
}

export interface MixOut {
  toApp(m: ServerMsg): void;
  toBackend(i: number, m: ClientMsg): void;
  /** This backend turned the room away: stop it trying again. */
  closeBackend(i: number): void;
  /** A backend with relay frames shows device `id` now: its relay route may open. */
  framesReach(id: string): void;
}

interface Side extends MixBackend {
  open: boolean;
  /** Has opened, or failed to, at least once: until then it may still answer. */
  tried: boolean;
  /** Sent its `peers`: this device is in the room there. */
  inRoom: boolean;
  /** Said `pending` and not `approved` since. */
  waiting: boolean;
  failed?: ErrorCode;
  locked: boolean;
  /** Who it shows us, and whether each still waits for the host. */
  seen: Map<string, boolean>;
  token?: string;
}

/** The host's token as the app keeps it: every backend's own, as `name:token` pairs. */
export function hostTokenFor(composite: string, name: string): string | undefined {
  // Before the mix there was only the Worker's.
  if (!composite.includes(':')) return name === 'worker' ? composite : undefined;
  for (const part of composite.split(','))
    if (part.startsWith(`${name}:`)) return part.slice(name.length + 1);
  return undefined;
}

/**
 * Several signaling backends at once, shown to the app as one room (item 66): whoever reaches the
 * others on any of them meets them. A device is here while some backend shows it; a handshake
 * message goes once, through the first backend (in the given order) that shows its recipient; the
 * host's decisions go to every backend, each with its own token. A backend's refusal counts only if
 * no other backend has the room or may still answer.
 */
export class SignalMix {
  private sides: Side[];
  /** The app has had its `peers` since it last lost every backend. */
  private appOpen = false;
  /** Host: devices it let in on some backend, let in on the others as they show up there. */
  private approved = new Set<string>();
  private heldError?: ErrorCode;
  /** Host: the lock as it last set it, kept on backends that come later or start unlocked. */
  private lock?: boolean;
  private shownLock?: boolean;
  /** The host token the app came back with (after a reload). */
  private given?: string;

  constructor(
    backends: MixBackend[],
    private readonly out: MixOut,
  ) {
    this.sides = backends.map((b) => ({ ...b, open: false, tried: false, inRoom: false, waiting: false, locked: false, seen: new Map() }));
  }

  private get isHost() {
    return this.sides.some((s) => s.token !== undefined);
  }

  /** The app's query, as backend `i` should get it. */
  query(i: number, q: Record<string, string>): Record<string, string> {
    const { host, ...rest } = q;
    if (!host) return q;
    // Kept until each backend answers, so the first to answer doesn't drop the others' tokens.
    this.given ??= host;
    const mine = hostTokenFor(host, this.sides[i].name);
    // We host this room, but this backend never had it (it was out of reach): make it there now.
    return mine ? { ...rest, host: mine } : { ...rest, mode: 'create' };
  }

  opened(i: number) {
    this.sides[i].open = this.sides[i].tried = true;
  }

  /** Backend `i` lost its connection. True when none is left open (the app then waits). */
  closed(i: number): boolean {
    const s = this.sides[i];
    s.open = s.inRoom = false;
    s.tried = true;
    const none = !this.sides.some((x) => x.open);
    if (none) this.appOpen = false;
    this.settle();
    return none;
  }

  /** Who to give a relay frame for `to`: a backend with frames that shows it. */
  framesTo(to: string): number {
    return this.sides.findIndex((s) => s.frames && s.open && s.seen.has(to));
  }

  fromApp(m: ClientMsg) {
    const each = (fn: (s: Side, i: number) => ClientMsg | undefined) =>
      this.sides.forEach((s, i) => {
        const msg = fn(s, i);
        if (msg && s.open) this.out.toBackend(i, msg);
      });
    const token = (s: Side) => ('token' in m ? hostTokenFor(m.token, s.name) : undefined);
    switch (m.t) {
      case 'relay': {
        const i = this.route(m.to);
        if (i >= 0) this.out.toBackend(i, m);
        return;
      }
      case 'approve':
      case 'deny':
        if (m.t === 'approve') this.approved.add(m.id);
        else this.approved.delete(m.id);
        return each((s) => {
          if (!s.seen.has(m.id) || !token(s)) return undefined;
          if (m.t === 'approve' && s.open) s.seen.set(m.id, false);
          return { ...m, token: token(s)! };
        });
      case 'lock':
        this.lock = m.on;
        return each((s) => (token(s) ? { ...m, token: token(s)! } : undefined));
      case 'bad':
        return each((s) => (s.seen.has(m.id) ? m : undefined));
    }
  }

  fromBackend(i: number, m: ServerMsg) {
    const s = this.sides[i];
    switch (m.t) {
      case 'peers':
        return this.peers(i, m.ids, new Set(m.pending ?? []));
      case 'join':
        return this.join(i, m.id, m.pending === true);
      case 'leave':
        s.seen.delete(m.id);
        if (!this.visible(m.id)) this.out.toApp(m);
        return;
      case 'host':
        s.token = m.token;
        this.out.toApp({ t: 'host', token: this.composite() });
        return this.keepLock(i);
      case 'lock':
        s.locked = m.on;
        // A reloaded host finds its room locked on one backend: it is locked on all of them.
        if (this.isHost && this.lock === undefined && m.on) this.lock = true;
        this.sides.forEach((_, j) => this.keepLock(j));
        return this.showLock();
      case 'pending':
        s.waiting = true;
        // Let in through another backend already: this one's host just hasn't heard yet.
        if (!this.sides.some((x) => x !== s && x.inRoom && !x.waiting)) this.out.toApp(m);
        return;
      case 'approved':
        s.waiting = false;
        return this.out.toApp(m);
      case 'error':
        return this.refused(i, m.code);
      default:
        // relay, ice-token
        return this.out.toApp(m);
    }
  }

  /** Host: backend `i` takes the lock as the host last set it. */
  private keepLock(i: number) {
    const s = this.sides[i];
    if (this.lock === undefined || !s.token || !s.open || s.locked === this.lock) return;
    this.out.toBackend(i, { t: 'lock', token: s.token, on: this.lock });
  }

  /** The room is locked as its host set it, or (for the others) if any backend says so. */
  private showLock() {
    const on = this.lock ?? this.sides.some((s) => s.locked);
    if (on === this.shownLock) return;
    this.shownLock = on;
    this.out.toApp({ t: 'lock', on });
  }

  private peers(i: number, ids: string[], pending: Set<string>) {
    const s = this.sides[i];
    const before = new Set(this.allSeen());
    s.inRoom = true;
    s.failed = undefined;
    s.waiting = false;
    const had = s.seen;
    s.seen = new Map(ids.map((id) => [id, pending.has(id)]));
    if (s.frames) for (const id of ids) if (!had.has(id)) this.out.framesReach(id);
    if (this.isHost) for (const id of ids) if (!pending.has(id)) this.approved.add(id);
    // Waiting here, but let in before: tell this backend too.
    for (const id of pending) if (this.approved.has(id)) this.approve(i, id);
    if (!this.appOpen) {
      this.appOpen = true;
      const all = this.allSeen();
      return this.out.toApp({
        t: 'peers',
        ids: all,
        ...(this.isHost ? { pending: all.filter((id) => this.waitsEverywhere(id)) } : {}),
      });
    }
    // Already in the room: a full list would restart every handshake, so only what changed.
    for (const id of before) if (!this.visible(id)) this.out.toApp({ t: 'leave', id });
    for (const id of ids)
      if (!before.has(id))
        this.out.toApp({ t: 'join', id, ...(this.waitsEverywhere(id) ? { pending: true } : {}) });
  }

  private join(i: number, id: string, pending: boolean) {
    const s = this.sides[i];
    const known = this.visible(id);
    const wasWaiting = known && this.waitsEverywhere(id);
    const newHere = !s.seen.has(id);
    s.seen.set(id, pending);
    if (s.frames && newHere) this.out.framesReach(id);
    if (pending && this.approved.has(id)) return this.approve(i, id);
    if (!pending && this.isHost) this.approved.add(id);
    if (!known || (wasWaiting && !pending))
      this.out.toApp({ t: 'join', id, ...(pending ? { pending: true } : {}) });
  }

  private approve(i: number, id: string) {
    const s = this.sides[i];
    if (!s.token || !s.open) return;
    s.seen.set(id, false);
    this.out.toBackend(i, { t: 'approve', token: s.token, id });
  }

  private refused(i: number, code: ErrorCode) {
    const s = this.sides[i];
    // The host's own decisions: they hold on every backend.
    if (code === 'denied' || code === 'kicked') return this.out.toApp({ t: 'error', code });
    s.failed = code;
    s.inRoom = false;
    s.seen.clear();
    this.out.closeBackend(i);
    if (this.heldError === undefined || this.heldError === 'no-room') this.heldError = code;
    this.settle();
  }

  /** A held refusal reaches the app once no backend has the room or may still answer. */
  private settle() {
    if (this.heldError === undefined) return;
    if (this.sides.some((s) => s.inRoom)) {
      this.heldError = undefined;
      return;
    }
    if (this.sides.some((s) => !s.failed && (s.open || !s.tried))) return;
    const code = this.heldError;
    this.heldError = undefined;
    this.out.toApp({ t: 'error', code });
  }

  private route(to: string): number {
    const i = this.sides.findIndex((s) => s.open && s.seen.has(to));
    return i >= 0 ? i : this.sides.findIndex((s) => s.open && s.inRoom);
  }

  private visible(id: string) {
    return this.sides.some((s) => s.seen.has(id));
  }

  /** Every backend that shows it says it is still waiting. */
  private waitsEverywhere(id: string) {
    return this.sides.every((s) => s.seen.get(id) !== false);
  }

  private allSeen() {
    return [...new Set(this.sides.flatMap((s) => [...s.seen.keys()]))];
  }

  private composite() {
    return this.sides
      .map((s) => [s.name, s.token ?? (this.given && hostTokenFor(this.given, s.name))] as const)
      .filter(([, token]) => token)
      .map(([name, token]) => `${name}:${token}`)
      .join(',');
  }
}
