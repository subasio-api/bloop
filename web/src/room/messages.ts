import { cleanDecor, type Decor } from '../lib/decor.ts';
import { mentions } from '../lib/mention.ts';
import { cleanName, linkDevices, LINK_PREFIX, parseLinkCode, type Device } from '../lib/people.ts';
import { bloop } from '../lib/sound.ts';
import { patch, patchPeer, useBloop } from '../store.ts';
import type { Ctrl } from '../transport/ctrl.ts';
import type { Peer } from '../transport/peer.ts';
import { alertMe } from './alert.ts';
import { keepVerifiedName } from './keys.ts';

/** Your own device is saved to my people when linking finishes (the saving code loads only then). */
const rememberLinked = (d: Device) =>
  void import('./remember.ts')
    .then((m) => m.rememberLinked(d))
    .catch(() => patch({ warning: `Linked, but ${d.name} couldn’t be saved to my people on this device.` }));

export interface MessagesHost {
  /** This device's identity key. */
  myKey(): string;
  /** The names this device goes by. */
  me(): { name: string; owner?: string };
  /** Peers we may talk to. */
  connected(): Peer[];
}

/**
 * Everything said in a room that isn't a file: texts, chat, typing, file requests, names, linking
 * your own devices, and the host's decor. All of it goes over the encrypted data channel.
 */
export class Messages {
  private lastTyping = 0;
  private renameTimer?: ReturnType<typeof setTimeout>;
  private linkNonce?: string;
  private linkingWith?: string;

  constructor(private readonly host: MessagesHost) {}

  private to(keys: string[], m: Ctrl) {
    for (const p of this.host.connected()) if (keys.includes(p.device!.key)) p.send(m);
  }

  private toAll(m: Ctrl) {
    for (const p of this.host.connected()) p.send(m);
  }

  sendText(body: string, keys: string[]) {
    if (keys.length) patch({ sentOnce: true });
    const id = crypto.randomUUID();
    this.to(keys, { t: 'text', id, body });
    const from = this.host.myKey();
    patch((s) => ({ inbox: [{ id, from, at: Date.now(), text: body }, ...s.inbox] }));
  }

  chat(body: string) {
    const msg = { t: 'chat' as const, id: crypto.randomUUID(), body, at: Date.now() };
    this.toAll(msg);
    const from = this.host.myKey();
    patch((s) => ({ chat: [...s.chat, { id: msg.id, from, body, at: msg.at }] }));
  }

  typing() {
    if (Date.now() - this.lastTyping < 2000) return;
    this.lastTyping = Date.now();
    this.toAll({ t: 'typing' });
  }

  /** Ask these devices for a file. They get a card with "Choose files to send"; nothing is browsable. */
  requestFile(keys: string[], note: string) {
    const clean = note.trim().slice(0, 200);
    for (const p of this.host.connected())
      if (keys.includes(p.device!.key)) p.send({ t: 'ask', id: crypto.randomUUID(), note: clean });
  }

  /** Host only: change the room's look here and for everyone connected. */
  setDecor(d: Decor) {
    if (!useBloop.getState().host) return;
    const clean = cleanDecor(d);
    patch({ decor: clean });
    this.toAll({ t: 'decor', d: clean });
  }

  /** The person renamed this device: a name is typed letter by letter, so tell the others once it settles. */
  renamed() {
    clearTimeout(this.renameTimer);
    this.renameTimer = setTimeout(() => {
      const { name, owner } = this.host.me();
      this.toAll({ t: 'name', name, owner });
    }, 400);
  }

  stop() {
    clearTimeout(this.renameTimer);
  }

  /** A fresh one-time code for "Link my device". Showing a new one cancels the old one. */
  linkOffer(): string {
    const hex = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join('');
    this.linkNonce = hex;
    return `${LINK_PREFIX}${this.host.myKey()}.${hex}`;
  }

  /** Use the code shown on your other device. Returns false if it is not a code or that device is not here. */
  linkWith(text: string): boolean {
    const c = parseLinkCode(text);
    const p = c && this.host.connected().find((x) => x.device!.key === c.key);
    if (!c || !p) return false;
    this.linkingWith = c.key;
    p.send({ t: 'link', nonce: c.nonce });
    return true;
  }

  /** A message from a device that is let in and trusted. False if it isn't one of these. */
  onMsg(p: Peer, m: Ctrl): boolean {
    const d = p.device!;
    const from = d.key;
    switch (m.t) {
      case 'name': {
        const name = cleanName(m.name);
        if (!name) break;
        const device: Device = { key: from, name, kind: d.kind, owner: cleanName(m.owner) };
        p.device = device;
        patchPeer(p.id, { device });
        patch((s) => ({ known: { ...s.known, [from]: device } }));
        keepVerifiedName(device);
        break;
      }
      case 'text':
        patch((s) => ({ inbox: [{ id: m.id, from, at: Date.now(), text: m.body }, ...s.inbox] }));
        bloop('text');
        alertMe('text', d);
        break;
      case 'chat': {
        patch((s) => {
          const { [from]: _, ...typing } = s.typing;
          return { chat: [...s.chat, { id: m.id, from, body: m.body, at: m.at }], typing };
        });
        const me = this.host.me();
        const mine = [me.name, me.owner ?? ''];
        const kind = mine.some((n) => mentions(String(m.body), n)) ? 'mention' : 'chat';
        bloop(kind);
        alertMe(kind, d, String(m.body));
        break;
      }
      case 'ask':
        if (typeof m.note !== 'string' || typeof m.id !== 'string') break;
        patch((s) => ({
          inbox: [
            { id: m.id, from, at: Date.now(), ask: { note: m.note.slice(0, 200) } },
            ...s.inbox,
          ],
        }));
        bloop('request');
        alertMe('request', d, m.note.slice(0, 200) || undefined);
        break;
      case 'link':
        // Only the device that showed the code, and only once.
        if (this.linkNonce && m.nonce === this.linkNonce) {
          this.linkNonce = undefined;
          patch((s) => ({ groups: linkDevices(s.groups, this.host.myKey(), from) }));
          if (p.device) rememberLinked(p.device);
          p.send({ t: 'linked' });
        }
        break;
      case 'linked':
        if (this.linkingWith === from) {
          this.linkingWith = undefined;
          patch((s) => ({ groups: linkDevices(s.groups, this.host.myKey(), from) }));
          if (p.device) rememberLinked(p.device);
        }
        break;
      case 'decor':
        // The host decides the look; our own saved style is only used when we host.
        if (!useBloop.getState().host) patch({ roomDecor: cleanDecor(m.d) });
        break;
      case 'typing':
        patch((s) => ({ typing: { ...s.typing, [from]: Date.now() } }));
        break;
      default:
        return false;
    }
    return true;
  }
}
