import { useEffect, useMemo, useState } from 'react';
import { ArrowLeft, Camera, KeyRound, QrCode } from 'lucide-react';
import { identity } from '../../lib/identity.ts';
import { preloadPake } from '../../lib/pake.ts';
import { parseCode, QR_PREFIX } from '../../lib/pairing/code.ts';
import type { FailReason, PairMode } from '../../lib/pairing/session.ts';
import { go, type PairStart } from '../nav.ts';
import { ThemeToggle } from '../bits.tsx';
import { Orb } from '../Orb.tsx';
import { Scanner } from '../Scanner.tsx';
import { PairDone } from './PairDone.tsx';
import { PairShow } from './PairShow.tsx';
import { SavedPeople } from './SavedPeople.tsx';
import { usePairing } from './usePairing.ts';

const FAILED: Record<FailReason, string> = {
  'wrong-code': 'The codes didn’t match. Make a new code and try again.',
  'wrong-device': 'A different device answered that QR code. Nothing was saved.',
  'bad-qr': 'That isn’t a bloop pairing code.',
  'no-one': 'Nobody is showing that code right now. Check the number, and keep the code open on the other device.',
  busy: 'That code is already in use. Make a new one.',
  gone: 'The other device left before pairing finished.',
  expired: 'The code expired. Make a new one.',
  unreachable: 'Can’t reach the bloop server. Check your connection and try again.',
  failed: 'Pairing didn’t work. Try again.',
};

/** A typed code (`7-acorn-amber`) or the pasted text of a QR code. */
function readInput(text: string): PairMode | undefined {
  const t = text.trim();
  if (t.toUpperCase().startsWith(QR_PREFIX)) return { kind: 'scan-qr', payload: t };
  const code = parseCode(t);
  return code && { kind: 'enter-code', code };
}

/** "Add a person": pair once, compare the safety number, and save them on this device. */
export function Pair({ start }: { start?: PairStart }) {
  const [mode, setMode] = useState<PairMode | undefined>(start);
  const [attempt, setAttempt] = useState(0);
  const [blocked, setBlocked] = useState(false);
  const [saved, setSaved] = useState(0);
  const state = usePairing(mode, attempt);
  useEffect(() => {
    preloadPake();
    // A second tab has a throwaway identity: a contact saved there would point at nothing.
    void identity().then((me) => setBlocked(Boolean(me.throwaway)));
  }, []);
  const reset = () => setMode(undefined);

  let body: React.ReactNode;
  if (blocked)
    body = (
      <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
        bloop is open in another tab. Add people from that tab.
      </p>
    );
  else if (!mode) body = <Start onMode={setMode} />;
  else if (state?.step === 'failed')
    body = (
      <div className="flex flex-col gap-4">
        <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
          {FAILED[state.reason]}
        </p>
        <div className="flex flex-wrap gap-3">
          <button className="btn tone-violet" onClick={() => setAttempt((n) => n + 1)}>
            Try again
          </button>
          <button className="btn btn-quiet" onClick={reset}>
            Back
          </button>
        </div>
      </div>
    );
  else if (state?.step === 'paired')
    body = (
      <PairDone
        state={state}
        onDone={(didSave) => {
          if (didSave) setSaved((n) => n + 1);
          reset();
        }}
      />
    );
  else if (state?.step === 'waiting')
    body = (
      <PairShow
        state={state}
        onSwitch={() => setMode({ kind: mode.kind === 'show-code' ? 'show-qr' : 'show-code' })}
        onCancel={reset}
      />
    );
  else
    body = (
      <p role="status" className="text-lg text-muted">
        {state?.step === 'working' ? 'Pairing…' : 'Connecting…'}
      </p>
    );

  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5 sm:p-6">
      <div className="flex items-center justify-between">
        <button onClick={() => go('/')} className="btn btn-quiet">
          <ArrowLeft size={18} /> Back
        </button>
        <ThemeToggle />
      </div>
      <div className="surface flex flex-col gap-5 border border-edge p-5 sm:p-7">
        <div className="flex items-center gap-3">
          <Orb color="var(--c-violet)" size={56} />
          <h1 className="font-display text-4xl sm:text-5xl">Add a person</h1>
        </div>
        {body}
      </div>
      {!mode && <SavedPeople key={saved} />}
    </main>
  );
}

function Start({ onMode }: { onMode: (m: PairMode) => void }) {
  const [text, setText] = useState('');
  const [error, setError] = useState<string>();
  const [scanning, setScanning] = useState(false);
  const show = useMemo(() => ({ kind: 'show-code' }) as const, []);
  const use = (t: string) => {
    const m = readInput(t);
    if (m) onMode(m);
    else setError('That doesn’t look like a pairing code. It’s number-word-word, like 7-acorn-amber.');
  };
  return (
    <div className="flex flex-col gap-5">
      <p className="text-muted">
        Pair once with someone’s device and bloop remembers them. One of you shows a code, the
        other enters it.
      </p>
      <button className="btn tone-violet !py-4 text-xl" onClick={() => onMode(show)}>
        <KeyRound size={22} /> Show a code
      </button>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          use(text);
        }}
        className="flex flex-col gap-3"
      >
        <label htmlFor="pair-input" className="text-sm font-extrabold uppercase tracking-widest text-muted">
          Or enter their code
        </label>
        <input
          id="pair-input"
          autoCapitalize="none"
          autoComplete="off"
          spellCheck={false}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="7-acorn-amber"
          className="rounded-xl border border-line bg-bg px-5 py-3 font-display text-2xl text-text outline-none placeholder:text-muted focus:border-violet"
        />
        {error && (
          <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold text-text">
            {error}
          </p>
        )}
        <div className="flex flex-wrap gap-3">
          <button className="btn tone-cyan">Pair</button>
          <button type="button" onClick={() => setScanning((s) => !s)} className="btn btn-quiet">
            {scanning ? <QrCode size={18} /> : <Camera size={18} />}
            {scanning ? 'Stop scanning' : 'Scan their QR code'}
          </button>
        </div>
      </form>
      {scanning && <Scanner onResult={use} onError={setError} />}
    </div>
  );
}
