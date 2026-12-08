import { bytesToHex } from '@noble/hashes/utils.js';
import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { SIGNAL_HOST, SIGNAL_WS_PROTOCOL } from '../lib/env.ts';

/**
 * Where two devices meet to pair, until bloop's own Nostr signaling exists (W63): a signaling Worker
 * room named after the pairing topic. The device showing the code creates it and lets the first
 * device in on its own (SPAKE2 or the QR secret does the checking), then locks it. The Worker only
 * ever sees the topic (a hash) and sealed bytes.
 */

export type MailboxEvent =
  | { t: 'partner' }
  | { t: 'data'; data: Uint8Array }
  /** `taken`: someone else is showing a code with this number. `no-room`: nobody is showing it. */
  | { t: 'error'; code: string };

export interface Mailbox {
  send(data: Uint8Array): void;
  close(): void;
}

export type MailboxOpener = (
  topic: Uint8Array,
  role: 'show' | 'join',
  onEvent: (e: MailboxEvent) => void,
) => Mailbox;

const toBase64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const fromBase64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

export const openPairMailbox: MailboxOpener = (topic, role, onEvent) => {
  const id = crypto.randomUUID();
  const room = `pair-${bytesToHex(topic)}`;
  const query = new URLSearchParams({ _pk: id, ...(role === 'show' ? { mode: 'create' } : {}) });
  const socket = new WebSocket(`${SIGNAL_WS_PROTOCOL}://${SIGNAL_HOST}/parties/room/${room}?${query}`);
  let partner: string | undefined;
  let token: string | undefined;
  let done = false;
  const out = (m: ClientMsg) => socket.send(JSON.stringify(m));
  const fail = (code: string) => {
    if (done) return;
    done = true;
    onEvent({ t: 'error', code });
    socket.close();
  };
  const meet = (who: string) => {
    partner = who;
    onEvent({ t: 'partner' });
  };

  socket.addEventListener('message', (e) => {
    if (typeof e.data !== 'string') return;
    let m: ServerMsg;
    try {
      m = JSON.parse(e.data) as ServerMsg;
    } catch {
      return;
    }
    if (m.t === 'error') return fail(m.code);
    if (m.t === 'host') token = m.token;
    // The shower: the first device to arrive is let in and the room is locked behind it.
    else if (m.t === 'join' && role === 'show' && !partner && token) {
      out({ t: 'approve', token, id: m.id });
      out({ t: 'lock', token, on: true });
      meet(m.id);
    }
    // The joiner: the shower is the one device it can see.
    else if (m.t === 'peers' && role === 'join' && !partner && m.ids[0]) meet(m.ids[0]);
    else if (m.t === 'relay' && m.from === partner && typeof m.data === 'string')
      onEvent({ t: 'data', data: fromBase64(m.data) });
    else if (m.t === 'leave' && m.id === partner) fail('left');
  });
  socket.addEventListener('close', () => fail('closed'));
  socket.addEventListener('error', () => fail('unreachable'));

  return {
    send(data) {
      if (partner && socket.readyState === WebSocket.OPEN)
        out({ t: 'relay', to: partner, data: toBase64(data) });
    },
    close() {
      done = true;
      socket.close();
    },
  };
};
