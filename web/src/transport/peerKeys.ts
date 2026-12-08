import { b64, sessionHash, signalKey, unb64 } from '../lib/crypto.ts';
import {
  Opener,
  Sealer,
  Stream,
  appBase,
  deriveAppKey,
  deriveTransferKey,
  type StreamId,
} from '../lib/appCrypto.ts';
import type { Ctrl } from './ctrl.ts';

const textEnc = new TextEncoder();

/**
 * One connection's keys, all from its PAKE, and the sealing of its control messages. The first
 * message each way (who we are) is sealed with the room key; everything after, with an app key that
 * also binds both devices' identity keys.
 */
export class PeerKeys {
  /** Seals the signaling (hello, descriptions, candidates), relay frames and our `hi`. */
  room?: CryptoKey;
  /** What both sides sign in their `hi`; set once we said ours. */
  hash?: Uint8Array;
  private pakeKey?: Uint8Array;
  /** HKDF base from the PAKE key: app keys and per-transfer keys come from it. */
  private base?: CryptoKey;
  private hiTx?: Sealer;
  private hiRx?: Opener;
  private tx?: Sealer;
  private rx?: Opener;

  /** `dir`: direction bits for nonces; the initiator is 0, the other side 1. */
  constructor(readonly dir: 0 | 1) {}

  get other(): 0 | 1 {
    return this.dir ? 0 : 1;
  }

  /** The key exchange finished: derive the room key and the base for everything after it. */
  async fromPake(pakeKey: Uint8Array) {
    this.pakeKey = pakeKey;
    this.room = await signalKey(pakeKey);
    this.base = await appBase(pakeKey);
    this.hiTx = new Sealer(this.room, this.dir, Stream.hi);
    this.hiRx = new Opener(this.room, this.other, Stream.hi);
    return this.room;
  }

  /** Ties the hello to this pair's own key exchange, whichever route carries it. */
  helloHash() {
    this.hash = sessionHash(this.pakeKey!, 'bloop-session', 'bloop-session');
    return this.hash;
  }

  /** Can a `hi` be checked yet? */
  get canVerify() {
    return !!this.hash && !!this.base;
  }

  /** The other device proved who it is: from here on, seal with the app key. */
  async useApp(mine: string, theirs: string) {
    const appKey = await deriveAppKey(this.base!, mine, theirs);
    this.tx = new Sealer(appKey, this.dir, Stream.ctrl);
    this.rx = new Opener(appKey, this.other, Stream.ctrl);
  }

  /** One control message, sealed for the wire; nothing while its key isn't there yet. */
  async seal(m: Ctrl): Promise<string | undefined> {
    const hi = m.t === 'hi';
    const stream: StreamId = hi ? Stream.hi : Stream.ctrl;
    const sealer = hi ? this.hiTx : this.tx;
    if (!sealer) return;
    const frame = await sealer.seal(textEnc.encode(JSON.stringify(m)));
    const out = new Uint8Array(1 + frame.length);
    out[0] = stream;
    out.set(frame, 1);
    return b64(out);
  }

  /**
   * One control message from the wire, or nothing if it isn't one to take (a second `hi` once
   * `known`, or a stream we have no key for). Throws when it fails its check.
   */
  async open(wire: string, known: boolean): Promise<Ctrl | undefined> {
    const f = unb64(wire);
    const hi = f[0] === Stream.hi;
    if (!hi && f[0] !== Stream.ctrl) return;
    const opener = hi ? this.hiRx : this.rx;
    if (!opener || (hi && known)) return;
    const m = JSON.parse(new TextDecoder().decode(await opener.open(f.subarray(1)))) as Ctrl;
    if ((m.t === 'hi') !== hi) return;
    return m;
  }

  /** A per-transfer key: the sender picks the salt, the receiver reads it from the offer. */
  transferKey(mine: string, theirs: string, salt: Uint8Array) {
    return deriveTransferKey(this.base!, mine, theirs, salt);
  }
}
