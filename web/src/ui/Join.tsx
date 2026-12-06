import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Camera } from 'lucide-react';
import { codeFromLocation, parseCode, type RoomCode } from '@bloop/shared';
import { go, roomPath } from './nav.ts';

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
  const join = (c: RoomCode | null) => (c ? go(roomPath(c), { create: false }) : setError('That doesn’t look like a Bloop code. It’s word-number-word, like tiger-42-moon.'));

  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-6 p-6">
      <button onClick={() => go('/')} className="flex items-center gap-2 self-start text-muted hover:text-white">
        <ArrowLeft size={18} /> Back
      </button>
      <h1 className="font-display text-4xl font-bold">Join a room</h1>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          join(readInput(text));
        }}
        className="flex flex-col gap-4"
      >
        <label htmlFor="code" className="text-muted">Room code</label>
        <input
          id="code"
          autoFocus
          autoCapitalize="none"
          autoComplete="off"
          spellCheck={false}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="tiger-42-moon"
          className="rounded-2xl border-2 border-line bg-panel px-5 py-4 font-display text-3xl outline-none focus:border-cyan"
        />
        {error && <p role="alert" className="text-coral">{error}</p>}
        <button className="rounded-2xl bg-gradient-to-r from-cyan to-lime py-4 font-display text-2xl font-bold text-ink">Join</button>
      </form>
      <button onClick={() => setScanning((s) => !s)} className="flex items-center justify-center gap-2 rounded-2xl border-2 border-line py-3 text-lg">
        <Camera size={20} /> {scanning ? 'Stop scanning' : 'Scan QR code'}
      </button>
      {scanning && <Scanner onResult={(t) => join(readInput(t))} onError={setError} />}
    </main>
  );
}

function Scanner({ onResult, onError }: { onResult: (text: string) => void; onError: (e: string) => void }) {
  const video = useRef<HTMLVideoElement>(null);
  const cb = useRef({ onResult, onError });
  cb.current = { onResult, onError };
  useEffect(() => {
    let stop = () => {};
    import('qr-scanner').then(({ default: QrScanner }) => {
      const s = new QrScanner(video.current!, (r) => cb.current.onResult(r.data), { returnDetailedScanResult: true });
      s.start().catch(() => cb.current.onError('Camera not available. Type the code instead.'));
      stop = () => s.destroy();
    });
    return () => stop();
  }, []);
  return <video ref={video} className="aspect-square w-full rounded-2xl bg-panel object-cover" muted playsInline />;
}
