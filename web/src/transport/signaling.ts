import type { ClientMsg, RoomCode, ServerMsg } from '@bloop/shared';
import { nostrRelays } from '../lib/env.ts';
import { PUBLIC_STUN } from '../lib/publicStun.ts';
import { patch, useBloop } from '../store.ts';
import type { ConnectionLog } from './connectionLog.ts';
import { nostrSocket, type SignalSocket } from './signalSocket.ts';

export interface SignalingHooks {
  /** Sent with every (re)connect. */
  query(): Record<string, string>;
  onMsg(m: ServerMsg): void;
}

/** The room's signaling: public Nostr relays (local ones in dev and tests). No server of our own. */
export const openSignal = (code: RoomCode, id: string, query: () => Record<string, string>) =>
  nostrSocket(code, id, query, nostrRelays());

/** The room's connection to signaling: its messages; WebRTC uses fixed public STUN. */
export class Signaling {
  readonly iceServers: Promise<RTCIceServer[]> = Promise.resolve(PUBLIC_STUN);
  private socket: SignalSocket;

  constructor(
    code: RoomCode,
    id: string,
    private readonly log: ConnectionLog,
    private readonly hooks: SignalingHooks,
  ) {
    this.socket = openSignal(code, id, () => hooks.query());
    this.socket.onOpen = () => log.add('signaling open');
    this.socket.onError = () => log.add('signaling error');
    this.socket.onMessage = (data) => this.onMsg(JSON.parse(data) as ServerMsg);
    this.socket.onClose = (code) => {
      log.add(`signaling closed (${code})`);
      if (useBloop.getState().status === 'open') patch({ status: 'connecting' });
    };
  }

  private onMsg(m: ServerMsg) {
    // Relayed messages are logged by the peer they are for.
    if (m.t !== 'relay') {
      const about = m.t === 'error' ? m.code : 'id' in m ? m.id.slice(0, 8) : '';
      this.log.add(`server: ${m.t} ${about}`.trimEnd());
    }
    this.hooks.onMsg(m);
  }

  send(m: ClientMsg) {
    this.socket.send(JSON.stringify(m));
  }

  get state() {
    return this.socket.state;
  }

  /** The person pressed Retry while signaling was unreachable. */
  reconnect() {
    this.socket.reconnect();
  }

  close() {
    this.socket.close();
  }
}
