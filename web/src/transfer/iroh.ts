import type { NativeEvent, NativeOffer, NativeTransfers } from '../platform/nativeTransfer.ts';
import { isNative, type Outgoing } from './outgoing.ts';

/**
 * The app-to-app route (`docs/connectivity.md`): when both ends are the desktop app, a picked
 * file is offered in Rust and its one-time ticket rides along in the usual offer, inside the
 * room's encrypted channel. The receiving app fetches it over iroh once its person accepts. If
 * anything about that fails, the file goes the old way instead, and nobody sees an error.
 */

/** How long a receiver waits for the app-to-app transfer to start before taking the file the old way. */
const IROH_START_MS = 20_000;

/** How long the sender waits for the app to make an offer (Tor may be starting) before sending the old way. */
const OFFER_MS = 15_000;

/**
 * Sender: a native offer for this file if the receiver is the app too and the file is a picked
 * path. `contact`: the receiver's key if they are one of your people (the app offers from the
 * endpoint their trust allows). Undefined means "go the old way"; it never throws.
 */
export async function offerIroh(
  api: NativeTransfers | null,
  file: Outgoing,
  peerHasIroh: boolean,
  contact?: string,
  waitMs = OFFER_MS,
): Promise<NativeOffer | undefined> {
  if (!api || !peerHasIroh || !isNative(file)) return;
  const offering = api.offer([file.path], contact);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<'late'>((resolve) => (timer = setTimeout(() => resolve('late'), waitMs)));
  try {
    const offered = await Promise.race([offering, late]);
    if (offered !== 'late') return offered;
    // Too slow: the file goes the old way, and the offer, if it still comes, is taken back.
    void offering.then((o) => api.withdraw(o.id)).catch(() => {});
    console.info('bloop: the app-to-app offer took too long, sending the old way');
  } catch (e) {
    console.info('bloop: no app-to-app offer, sending the old way:', String(e));
  } finally {
    clearTimeout(timer);
  }
}

/** Sender: the ticket is no longer needed (taken the old way, finished, or the attempt ended). */
export function withdrawIroh(api: NativeTransfers | null, offer: NativeOffer | undefined) {
  if (api && offer) void api.withdraw(offer.id).catch(() => {});
}

/** Receiver: the app can fetch this offer itself. */
export const canFetch = (api: NativeTransfers | null, ticket: string | undefined): boolean =>
  !!api && !!ticket;

export type IrohResult = { saved: string[] } | { fallback: string } | { cancelled: true };

export interface IrohHooks {
  /** Bytes saved so far (on resuming, it starts at what was kept). */
  progress(bytes: number): void;
  /** The app's id for this receive, for pausing and cancelling it. */
  started?(id: string): void;
  /** The sender's key if they are one of your people (the app fetches as their trust allows). */
  contact?: string;
  /** The folders the file sat in inside a sent folder, so it is saved in them (`Trip/day 1`). */
  into?: string;
}

/**
 * Receiver: fetches an accepted offer into Downloads. Resolves with where it was saved, with
 * "cancelled" (either side; no partial file is left), or with why it should be taken the old
 * way: the fetch failed, or nothing moved within `startMs`. Pausing doesn't end it.
 */
export function receiveIroh(
  api: NativeTransfers,
  ticket: string,
  hooks: IrohHooks,
  startMs = IROH_START_MS,
): Promise<IrohResult> {
  return new Promise((resolve) => {
    let id: string | undefined;
    let moving = false;
    let settled = false;
    let stop = () => {};
    // Events can arrive before `accept` returns the id they carry.
    const early: NativeEvent[] = [];
    const end = (r: IrohResult) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      stop();
      resolve(r);
    };
    const timer = setTimeout(() => {
      if (!moving) end({ fallback: 'the app-to-app connection did not start' });
    }, startMs);
    const on = (e: NativeEvent) => {
      if (e.direction !== 'receive') return;
      if (id === undefined) return void early.push(e);
      if (e.id !== id) return;
      if (e.state === 'active' || e.state === 'paused') {
        moving = true;
        hooks.progress(e.done);
      } else if (e.state === 'done') end({ saved: e.saved });
      else if (e.state === 'cancelled') end({ cancelled: true });
      else if (e.state === 'failed') end({ fallback: e.error ?? 'the app-to-app transfer failed' });
    };
    api
      .listen(on)
      .then(async (unlisten) => {
        stop = unlisten;
        if (settled) return unlisten();
        id = await (hooks.into ? api.accept(ticket, hooks.contact, hooks.into) : api.accept(ticket, hooks.contact));
        hooks.started?.(id);
        for (const e of early.splice(0)) on(e);
      })
      .catch((e) => end({ fallback: String(e) }));
  });
}
