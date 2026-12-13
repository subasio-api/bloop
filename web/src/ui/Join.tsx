import { useEffect, useState } from 'react';
import { ArrowLeft, Camera } from 'lucide-react';
import { readConnectCode } from '../lib/connectCode.ts';
import { go, openPair, roomPath } from './nav.ts';
import { ThemeToggle } from './bits.tsx';
import { Orb } from './Orb.tsx';
import { Scanner } from './Scanner.tsx';
import { preloadRoom } from './preload.ts';

const NOT_A_CODE =
  'That doesn’t look like a Bloop code. It’s word-number-word, like tiger-42-moon.';
const LINK_HERE =
  'That is a code for linking your own devices. Paste it in a room where both devices are.';

/** Takes a typed or scanned room code or link to the room, or a pairing code to "Add a person".
 *  Returns an error to show, or nothing when it went there. */
function connect(text: string): string | undefined {
  const c = readConnectCode(text);
  if (!c) return NOT_A_CODE;
  if (c.kind === 'link-device') return LINK_HERE;
  if (c.kind === 'room') go(roomPath(c.code), { create: false });
  else if (c.kind === 'pair-code') openPair({ kind: 'enter-code', code: c.code });
  else openPair({ kind: 'scan-qr', payload: c.payload });
  return undefined;
}

export function Join({ hint }: { hint?: string }) {
  useEffect(() => {
    preloadRoom();
  }, []);
  const [text, setText] = useState('');
  const [error, setError] = useState(hint);
  const [scanning, setScanning] = useState(false);
  const join = (text: string) => setError(connect(text));

  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5 sm:p-6">
      <div
        aria-hidden
        className="fixed inset-x-0 top-0 -z-10 h-[34vh] rounded-b-[3rem] border-b-[3px] border-edge"
        style={{
          background: 'linear-gradient(120deg, var(--band-from), var(--band-to))',
          boxShadow: 'var(--elev-lg)',
        }}
      />
      <div className="flex items-center justify-between">
        <button onClick={() => go('/')} className="btn btn-quiet">
          <ArrowLeft size={18} /> Back
        </button>
        <ThemeToggle />
      </div>
      <div className="surface flex flex-col gap-5 border border-edge p-5 sm:p-7">
        <div className="flex items-center gap-3">
          <Orb color="var(--c-cyan)" size={56} />
          <h1 className="font-display text-4xl sm:text-5xl">Join a room</h1>
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            join(text);
          }}
          className="flex flex-col gap-3"
        >
          <label
            htmlFor="code"
            className="text-sm font-extrabold uppercase tracking-widest text-muted"
          >
            Room code
          </label>
          <input
            id="code"
            autoFocus
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="tiger-42-moon"
            className="rounded-xl border border-line bg-bg px-5 py-4 font-display text-3xl text-text outline-none placeholder:text-muted focus:border-violet"
          />
          {error && (
            <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold text-text">
              {error}
            </p>
          )}
          <button className="btn tone-cyan !rounded-[1.4rem] py-4 text-3xl">Join</button>
        </form>
      </div>
      <button onClick={() => setScanning((s) => !s)} className="btn btn-quiet !py-3 text-lg">
        <Camera size={20} /> {scanning ? 'Stop scanning' : 'Scan QR code'}
      </button>
      {scanning && <Scanner onResult={join} onError={setError} />}
    </main>
  );
}
