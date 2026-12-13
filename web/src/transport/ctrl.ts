import type { Kind } from '../platform/device.ts';
import type { Decor } from '../lib/decor.ts';
import type { GameMsg } from '../lib/gameCtl.ts';
import type { FileOffer } from '../lib/transfer.ts';
import type { FailReason } from '../lib/transferErrors.ts';

/** Sent peer to peer on the encrypted control channel; the server never sees these. */
export type Ctrl =
  /**
   * `iroh`: this device is the desktop app and can send and fetch files itself (`transfer/iroh.ts`).
   * `z`: it takes packed file chunks (`lib/deflate.ts`).
   */
  | { t: 'hi'; key: string; name: string; owner?: string; kind: Kind; sig: string; iroh?: boolean; z?: boolean }
  /** The person changed their name or this device's name in Settings. */
  | { t: 'name'; name: string; owner?: string }
  /** Hang up: because the sender only accepts direct connections, or doesn't trust this one. */
  | { t: 'bye'; why: 'rejected' }
  | { t: 'text'; id: string; body: string }
  | { t: 'chat'; id: string; body: string; at: number }
  | { t: 'typing' }
  /** "Link my device": proves the sender scanned this device's one-time code. Never sent to the server. */
  | { t: 'link'; nonce: string }
  | { t: 'linked' }
  /** "Request a file": a short note; the other person picks what (if anything) to send. */
  | { t: 'ask'; id: string; note: string }
  /** The host's room style (wallpaper, ring colour, stickers). */
  | { t: 'decor'; d: Decor }
  /** A minigame move, invite or result. */
  | { t: 'game'; g: GameMsg }
  | FileOffer
  /** `ks` names the attempt being answered, so a late answer can't be taken for a newer one. */
  | { t: 'accept'; id: string; offset: number; ks?: string }
  | { t: 'prog'; id: string; bytes: number }
  | { t: 'ok'; id: string }
  /** The receiver could not store the file; `reason` lets the sender explain why. */
  | { t: 'bad'; id: string; reason?: FailReason }
  /** The receiver asks the sender to send an offered file again. */
  | { t: 'retry'; id: string }
  /** The sender no longer has the file a receiver asked to retry. */
  | { t: 'nojob'; id: string }
  /** The receiver pauses or resumes a file that is still arriving; the sender holds its chunks while paused. */
  | { t: 'pause'; id: string; on: boolean }
  /** The sender cancels a file that is still being sent; the receiver drops the partial file. */
  | { t: 'abort'; id: string }
  /** "Rename for this transfer": the name the receiver gets, before it has saved the file. */
  | { t: 'rename'; id: string; name: string }
  /** Receipt: the receiver saved the file (to a folder, Downloads, or the share sheet). */
  | { t: 'saved'; id: string };
