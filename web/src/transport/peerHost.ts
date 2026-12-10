import type { ClientMsg, RoomCode } from '@bloop/shared';
import type { Kind } from '../platform/device.ts';
import type { Identity } from '../lib/identity.ts';
import type { Arriving } from '../transfer/inbound.ts';
import type { ConnectionLog } from './connectionLog.ts';
import type { Ctrl } from './ctrl.ts';
import type { FrameRoutes } from './frameRoutes.ts';
import type { Peer } from './peer.ts';

/** What a peer needs from the room session it belongs to (implemented by `Mesh`). */
export interface PeerHost {
  readonly myId: string;
  readonly code: RoomCode;
  readonly id: Identity;
  /** Pairing over QR codes with no server. */
  readonly offline?: 'host' | 'guest';
  readonly log: ConnectionLog;
  readonly iceServers: Promise<RTCIceServer[]>;
  /** How this device introduces itself. */
  readonly me: { name: string; owner?: string; kind: Kind };
  /** Bytes for `to` still waiting to leave on its relay route. */
  frameBacklog(to: string): number;
  /** The iroh relay cards: ours to send, theirs to meet (none offline). */
  readonly frames?: Pick<FrameRoutes, 'card' | 'meet' | 'forget'>;
  signal(m: ClientMsg): void;
  /** Can relay frames reach this device? (Not offline, and not where only Nostr or trackers reach it.) */
  relayFramesTo(id: string): boolean;
  /** One encrypted relay frame for a peer (ciphertext only). */
  signalFrame(to: string, frame: Uint8Array): void;
  /** Is this device still in the room, as far as the server knows? */
  here(id: string): boolean;
  /** Must this device wait for the host's OK before anything is shown or sent? */
  holds(p: Peer): boolean;
  hold(p: Peer): unknown;
  /** The device proved who it is and is let in. */
  ready(p: Peer): unknown;
  wrongCode(p: Peer): unknown;
  gone(p: Peer, retry?: boolean): unknown;
  onCtrl(p: Peer, m: Ctrl): Promise<unknown>;
  onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array): Promise<unknown>;
}
