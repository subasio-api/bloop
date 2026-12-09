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

/**
 * Sender: a native offer for this file if the receiver is the app too and the file is a picked
 * path. Undefined means "go the old way"; it never throws.
 */
export async function offerIroh(
  api: NativeTransfers | null,
  file: Outgoing,
  peerHasIroh: boolean,
): Promise<NativeOffer | undefined> {
  if (!api || !peerHasIroh || !isNative(file)) return;
  try {
    return await api.offer([file.path]);
  } catch (e) {
    console.info('bloop: no app-to-app offer, sending the old way:', String(e));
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
        id = await api.accept(ticket);
        hooks.started?.(id);
        for (const e of early.splice(0)) on(e);
      })
      .catch((e) => end({ fallback: String(e) }));
  });
}
