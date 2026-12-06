import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Camera } from 'lucide-react';
import { codeFromLocation, parseCode, type RoomCode } from '@bloop/shared';
import { go, roomPath } from './nav.ts';
import { Blob, ThemeToggle } from './bits.tsx';

/** Accepts a typed code ("tiger 42 moon") or a pasted or scanned Bloop link. */
function readInput(text: string): RoomCode | null {
  try {
    const u = new URL(text.trim());
    return codeFromLocation(u.pathname, u.hash);
  } catch {
    return parseCode(text);
  }
}

export function Join({ hint }: { hint?: string }) {
  const [text, setText] = useState('');
  const [error, setError] = useState(hint);
  const [scanning, setScanning] = useState(false);
  const join = (c: RoomCode | null) =>
    c
      ? go(roomPath(c), { create: false })
      : setError('That doesn’t look like a Bloop code. It’s word-number-word, like tiger-42-moon.');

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
      <div className="surface flex flex-col gap-5 border-[3px] border-edge p-5 sm:p-7">
        <div className="flex items-center gap-3">
          <Blob color="var(--c-cyan)" size={56} seed={2} />
          <h1 className="font-display text-4xl sm:text-5xl">Join a room</h1>
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            join(readInput(text));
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
            className="rounded-2xl border-[3px] border-line bg-bg px-5 py-4 font-display text-3xl text-text outline-none placeholder:text-muted focus:border-violet"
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
      {scanning && <Scanner onResult={(t) => join(readInput(t))} onError={setError} />}
    </main>
  );
}

function Scanner({
  onResult,
  onError,
}: {
  onResult: (text: string) => void;
  onError: (e: string) => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const cb = useRef({ onResult, onError });
  useEffect(() => {
    cb.current = { onResult, onError };
  });
  useEffect(() => {
    let stop = () => {};
    import('qr-scanner').then(({ default: QrScanner }) => {
      const s = new QrScanner(video.current!, (r) => cb.current.onResult(r.data), {
        returnDetailedScanResult: true,
      });
      s.start().catch(() => cb.current.onError('Camera not available. Type the code instead.'));
      stop = () => s.destroy();
    });
    return () => stop();
  }, []);
  return (
    <video
      ref={video}
      className="aspect-square w-full rounded-3xl border-[3px] border-edge bg-card object-cover"
      muted
      playsInline
    />
  );
}
