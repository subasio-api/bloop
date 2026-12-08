import { concatBytes } from '@noble/hashes/utils.js';
import type { Mailbox, MailboxEvent, MailboxOpener } from '../../transport/pairMailbox.ts';
import { codeTopic, formatCode, generateCode, type PairCode } from './code.ts';
import { CodePairing, PairError, ScannedQr, ShowQr, type Exchange, type Paired, type Signer, type Spake } from './exchange.ts';
import { openHello, sealHello } from './hello.ts';
import { safetyNumber } from './safety.ts';

/** How this device takes part: it shows a code or a QR code, or it enters one. */
export type PairMode =
  | { kind: 'show-code' }
  | { kind: 'enter-code'; code: PairCode }
  | { kind: 'show-qr' }
  | { kind: 'scan-qr'; payload: string };

export type FailReason =
  | 'wrong-code'
  | 'wrong-device'
  | 'bad-qr'
  | 'no-one'
  | 'busy'
  | 'gone'
  | 'expired'
  | 'unreachable'
  | 'failed';

export type PairState =
  | { step: 'connecting' }
  /** Showing: the code or QR text to show, while waiting for the other device. */
  | { step: 'waiting'; code?: string; qr?: string }
  | { step: 'working' }
  | { step: 'paired'; peer: Uint8Array; pairSecret: Uint8Array; safety: string; name?: string }
  | { step: 'failed'; reason: FailReason };

export interface PairDeps {
  identity: Signer;
  /** The name sent to the other device once paired. */
  name: string;
  open: MailboxOpener;
  spake(code: PairCode): Promise<Spake>;
}

const SPAKE = 1;
const SEAL = 2;
const HELLO = 3;
/** New codes to try when someone else is already showing one with the same number. */
const TRIES = 5;

const MAILBOX_ERRORS: Record<string, FailReason> = {
  'no-room': 'no-one',
  'room-locked': 'busy',
  taken: 'busy',
  idle: 'expired',
  left: 'gone',
  closed: 'gone',
};

const PAIR_ERRORS: Record<string, FailReason> = { WrongCode: 'wrong-code', WrongDevice: 'wrong-device' };

/** Runs one pairing over a mailbox. Returns a function that stops it. */
export function startPairing(mode: PairMode, deps: PairDeps, onState: (s: PairState) => void): () => void {
  let mailbox: Mailbox | undefined;
  let stopped = false;
  let over = false;
  let code: CodePairing | undefined;
  let exchange: Promise<Exchange> | undefined;
  let paired: Paired | undefined;
  let chain: Promise<void> = Promise.resolve();
  let tries = 0;

  const set = (s: PairState) => !stopped && onState(s);
  const send = (tag: number, body: Uint8Array) => mailbox?.send(concatBytes(new Uint8Array([tag]), body));
  const fail = (reason: FailReason) => {
    if (over) return;
    over = true;
    mailbox?.close();
    set({ step: 'failed', reason });
  };
  const failWith = (e: unknown) =>
    fail(e instanceof PairError ? (PAIR_ERRORS[e.code] ?? 'failed') : 'failed');

  async function onPartner() {
    set({ step: 'working' });
    if (code) send(SPAKE, code.message);
    else if (exchange) send(SEAL, (await exchange).message);
  }

  async function onData(data: Uint8Array) {
    const body = data.subarray(1);
    if (data[0] === SPAKE && code && !exchange) {
      exchange = code.receive(body, deps.identity);
      send(SEAL, (await exchange).message);
    } else if (data[0] === SEAL && exchange && !paired) {
      const p = await (await exchange).finish(body);
      paired = p;
      over = true; // nothing after this point undoes the pairing
      const safety = safetyNumber(deps.identity.publicKey, p.peer);
      set({ step: 'paired', peer: p.peer, pairSecret: p.pairSecret, safety });
      send(HELLO, await sealHello(p.pairSecret, deps.identity.publicKey, deps.name));
    } else if (data[0] === HELLO && paired) {
      const name = await openHello(paired.pairSecret, paired.peer, body);
      const { peer, pairSecret } = paired;
      set({ step: 'paired', peer, pairSecret, safety: safetyNumber(deps.identity.publicKey, peer), name });
      mailbox?.close();
    }
  }

  function onError(code: string) {
    if (code === 'taken' && mode.kind === 'show-code' && ++tries < TRIES) return showCode();
    fail(MAILBOX_ERRORS[code] ?? 'unreachable');
  }

  // Events are handled one at a time, in order, though each step awaits crypto. Errors wait their
  // turn too: the other side leaving after a wrong code must not hide that its last message said so.
  const onEvent = (e: MailboxEvent) => {
    chain = chain
      .then(() => (e.t === 'error' ? onError(e.code) : e.t === 'partner' ? onPartner() : onData(e.data)))
      .catch(failWith);
  };

  async function showCode() {
    const c = generateCode();
    code = new CodePairing(await deps.spake(c));
    if (stopped) return;
    mailbox = deps.open(codeTopic(c), 'show', onEvent);
    set({ step: 'waiting', code: formatCode(c) });
  }

  async function begin() {
    set({ step: 'connecting' });
    if (mode.kind === 'show-code') return showCode();
    if (mode.kind === 'enter-code') {
      code = new CodePairing(await deps.spake(mode.code));
      if (!stopped) mailbox = deps.open(codeTopic(mode.code), 'join', onEvent);
      return;
    }
    if (mode.kind === 'show-qr') {
      const shown = new ShowQr(deps.identity.publicKey);
      exchange = shown.exchange(deps.identity);
      await exchange;
      if (stopped) return;
      mailbox = deps.open(shown.topic, 'show', onEvent);
      return set({ step: 'waiting', qr: shown.payload });
    }
    let scanned: ScannedQr;
    try {
      scanned = ScannedQr.parse(mode.payload);
    } catch {
      return fail('bad-qr');
    }
    exchange = scanned.exchange(deps.identity);
    await exchange;
    if (!stopped) mailbox = deps.open(scanned.topic, 'join', onEvent);
  }

  begin().catch(failWith);
  return () => {
    stopped = true;
    mailbox?.close();
  };
}
