import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { bytesToHex } from '@noble/hashes/utils.js';
import { initSync, Pake } from '../../pake/pkg/bloop_pake.js';
import type { MailboxEvent, MailboxOpener } from '../../transport/pairMailbox.ts';
import { codeContext, codePassword, parseCode } from './code.ts';
import { signerFromSeed } from './exchange.ts';
import { startPairing, type PairMode, type PairState } from './session.ts';

beforeAll(() => {
  initSync({ module: readFileSync(resolve(__dirname, '../../pake/pkg/bloop_pake_bg.wasm')) });
});

type Side = { onEvent: (e: MailboxEvent) => void; closed: boolean };

/** A pairing room, in memory: one shower per topic, the first joiner meets it. Records what passes. */
function hub() {
  const rooms = new Map<string, { show?: Side; join?: Side }>();
  const seen: Uint8Array[] = [];
  const later = (f: () => void) => setTimeout(f, 1);
  const open: MailboxOpener = (topic, role, onEvent) => {
    const id = bytesToHex(topic);
    const me: Side = { onEvent, closed: false };
    const room = rooms.get(id) ?? {};
    if (role === 'show' && room.show) {
      later(() => onEvent({ t: 'error', code: 'taken' }));
    } else if (role === 'join' && !room.show) later(() => onEvent({ t: 'error', code: 'no-room' }));
    else {
      room[role] = me;
      rooms.set(id, room);
      if (room.show && room.join) later(() => [room.show!, room.join!].forEach((s) => s.onEvent({ t: 'partner' })));
    }
    return {
      send(data) {
        seen.push(data);
        const other = role === 'show' ? room.join : room.show;
        if (other && !other.closed) later(() => other.onEvent({ t: 'data', data }));
      },
      close() {
        if (me.closed) return;
        me.closed = true;
        // The other side hears that this one left (its goodbye), after what this one sent before it,
        // as one sender's messages keep their order through a relay.
        const other = role === 'show' ? room.join : room.show;
        if (other && !other.closed) later(() => other.onEvent({ t: 'error', code: 'left' }));
      },
    };
  };
  return { open, seen, rooms };
}

const spake = async (c: NonNullable<ReturnType<typeof parseCode>>) => new Pake(codePassword(c), codeContext(c));

function run(mode: PairMode, open: MailboxOpener, seed: number, name: string) {
  const states: PairState[] = [];
  const identity = signerFromSeed(new Uint8Array(32).fill(seed));
  startPairing(mode, { identity, name, open, spake }, (s) => states.push(s));
  return states;
}

const until = async (f: () => boolean) => {
  for (let i = 0; i < 200 && !f(); i++) await new Promise((r) => setTimeout(r, 5));
  expect(f()).toBe(true);
};
const last = (s: PairState[]) => s[s.length - 1];
const named = (s: PairState[]) => last(s)?.step === 'paired' && 'name' in last(s);

describe('pairing session', () => {
  it('pairs by short code, swaps names, and both show the same safety number', async () => {
    const { open, seen } = hub();
    const a = run({ kind: 'show-code' }, open, 1, 'Sam');
    await until(() => last(a)?.step === 'waiting');
    const shown = last(a) as Extract<PairState, { step: 'waiting' }>;
    const b = run({ kind: 'enter-code', code: parseCode(shown.code!)! }, open, 2, 'Alex');
    await until(() => named(a) && named(b));
    const [pa, pb] = [last(a), last(b)] as Extract<PairState, { step: 'paired' }>[];
    expect(pa.pairSecret).toEqual(pb.pairSecret);
    expect(pa.safety).toBe('298517');
    expect(pb.safety).toBe('298517');
    expect([pa.name, pb.name]).toEqual(['Alex', 'Sam']);
    // The mailbox carries neither the words, the names, the keys nor the secret.
    const wire = seen.map((m) => new TextDecoder('latin1').decode(m)).join('');
    for (const secret of [shown.code!.split('-')[1], 'Sam', 'Alex']) expect(wire).not.toContain(secret);
    const hex = seen.map(bytesToHex).join('');
    for (const key of [pa.peer, pb.peer, pa.pairSecret]) expect(hex).not.toContain(bytesToHex(key));
  });

  it('fails on both sides with a wrong code', async () => {
    const { open } = hub();
    const a = run({ kind: 'show-code' }, open, 1, 'Sam');
    await until(() => last(a)?.step === 'waiting');
    const code = parseCode((last(a) as { code: string }).code)!;
    const wrong = { ...code, words: [code.words[0], code.words[1] === 'acorn' ? 'amber' : 'acorn'] as const };
    const b = run({ kind: 'enter-code', code: wrong }, open, 2, 'Alex');
    await until(() => last(a)?.step === 'failed' && last(b)?.step === 'failed');
    expect(last(a)).toEqual({ step: 'failed', reason: 'wrong-code' });
    expect(last(b)).toEqual({ step: 'failed', reason: 'wrong-code' });
  });

  it('pairs by QR code', async () => {
    const { open } = hub();
    const a = run({ kind: 'show-qr' }, open, 1, 'Sam');
    await until(() => last(a)?.step === 'waiting');
    const b = run({ kind: 'scan-qr', payload: (last(a) as { qr: string }).qr }, open, 2, 'Alex');
    await until(() => named(a) && named(b));
    expect((last(b) as { name: string }).name).toBe('Sam');
  });

  it('says why when it cannot start', async () => {
    const { open } = hub();
    const lonely = run({ kind: 'enter-code', code: parseCode('5-acorn-amber')! }, open, 2, 'Alex');
    const junk = run({ kind: 'scan-qr', payload: 'not a code' }, open, 2, 'Alex');
    await until(() => last(lonely)?.step === 'failed' && last(junk)?.step === 'failed');
    expect(last(lonely)).toEqual({ step: 'failed', reason: 'no-one' });
    expect(last(junk)).toEqual({ step: 'failed', reason: 'bad-qr' });
  });

  it('picks a new code when the number is already being shown', async () => {
    const { open } = hub();
    let refused = 0;
    // The first number shown is already in use: the session must move to a fresh code.
    const takenOnce: MailboxOpener = (topic, role, onEvent) => {
      if (role === 'show' && refused++ === 0) {
        setTimeout(() => onEvent({ t: 'error', code: 'taken' }), 1);
        return { send() {}, close() {} };
      }
      return open(topic, role, onEvent);
    };
    const a = run({ kind: 'show-code' }, takenOnce, 1, 'Sam');
    await until(() => a.filter((s) => s.step === 'waiting').length === 2);
    const b = run({ kind: 'enter-code', code: parseCode((last(a) as { code: string }).code)! }, open, 2, 'Alex');
    await until(() => named(a) && named(b));
  });
});
