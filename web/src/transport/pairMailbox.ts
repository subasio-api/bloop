import { bytesToHex } from '@noble/hashes/utils.js';
import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { nostrRelays } from '../lib/env.ts';
import type { HostMemory, HostState } from './nostr/keeper.ts';
import { nostrSocket } from './signalSocket.ts';

/**
 * Where two devices meet to pair: a Nostr room (the same signaling a room uses) keyed by the pairing
 * topic. The device showing the code makes it, lets the first device that knocks in on its own (SPAKE2
 * or the QR secret does the checking), then locks it. Relays see only the room's derived topic and
 * sealed bytes; the pairing messages inside are themselves SPAKE2 or sealed to the QR secret.
 */

export type MailboxEvent =
  | { t: 'partner' }
  | { t: 'data'; data: Uint8Array }
  /** `no-room`: nobody is showing it. `room-locked`: someone else paired with it first. */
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

/** No relay answers in this long: unreachable. */
const REACH_MS = 15_000;

const toBase64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const fromBase64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/** A pairing room is never resumed, so its host keeps nothing on the device. */
function inMemory(): HostMemory {
  let s: HostState | undefined;
  return { load: () => s, save: (x) => void (s = x) };
}

export const openPairMailbox: MailboxOpener = (topic, role, onEvent) => {
  const relays = nostrRelays();
  let partner: string | undefined;
  let token: string | undefined;
  let done = false;
  const nothing: Mailbox = { send() {}, close() {} };
  if (!relays.length) {
    queueMicrotask(() => onEvent({ t: 'error', code: 'unreachable' }));
    return nothing;
  }
  const code = { nameplate: 'pair', password: bytesToHex(topic) };
  const query = (): Record<string, string> => (role === 'show' ? { mode: 'create' } : {});
  const socket = nostrSocket(code, crypto.randomUUID(), query, relays, inMemory);
  const out = (m: ClientMsg) => socket.send(JSON.stringify(m));
  const fail = (why: string) => {
    if (done) return;
    done = true;
    clearTimeout(reach);
    onEvent({ t: 'error', code: why });
    socket.close();
  };
  const meet = (who: string) => {
    partner = who;
    onEvent({ t: 'partner' });
  };
  const reach = setTimeout(() => fail('unreachable'), REACH_MS);

  socket.onOpen = () => clearTimeout(reach);
  socket.onClose = () => fail('closed');
  socket.onError = () => fail('unreachable');
  socket.onMessage = (data) => {
    if (done) return;
    const m = JSON.parse(data) as ServerMsg;
    if (m.t === 'error') return fail(m.code);
    if (m.t === 'host') token = m.token;
    // The shower: the first device to knock is let in and the room is locked behind it.
    else if (m.t === 'join' && role === 'show' && !partner && token) {
      out({ t: 'approve', token, id: m.id });
      out({ t: 'lock', token, on: true });
      meet(m.id);
    }
    // The joiner sees only the shower, which speaks first once it has let the joiner in.
    else if (m.t === 'relay' && typeof m.data === 'string') {
      if (role === 'join' && !partner) meet(m.from);
      if (m.from === partner) onEvent({ t: 'data', data: fromBase64(m.data) });
    } else if (m.t === 'leave' && m.id === partner) fail('left');
  };

  return {
    send(data) {
      if (partner && !done && socket.state === 'open')
        out({ t: 'relay', to: partner, data: toBase64(data) });
    },
    close() {
      done = true;
      clearTimeout(reach);
      socket.close();
    },
  };
};
