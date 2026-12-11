import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Camera, Copy, QrCode, WifiOff } from 'lucide-react';
import QRCode from 'qrcode';
import { newCode, parseCode, type RoomCode } from '@bloop/shared';
import type { Mesh } from '../mesh.ts';
import { go } from './nav.ts';
import { ThemeToggle } from './bits.tsx';
import { Orb } from './Orb.tsx';
import { CopyButton } from './CopyButton.tsx';
import { Scanner } from './Scanner.tsx';

type Role = 'host' | 'guest';

/** The code is kept in history state, never in the URL, and never sent anywhere. */
function startOffline(role: Role, code: RoomCode) {
  // Only the spoken part: the other device types it in, so a link's secret has no use here.
  go('/offline', { offline: { role, nameplate: code.nameplate, password: code.password } });
}

/** Offline pairing, step 0: one device makes the room code, the other types it in. */
export function OfflineStart() {
  const [text, setText] = useState('');
  const [error, setError] = useState('');
  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5 sm:p-6">
      <div className="flex items-center justify-between">
        <button onClick={() => go('/')} className="btn btn-quiet">
          <ArrowLeft size={18} /> Back
        </button>
        <ThemeToggle />
      </div>
      <div className="surface flex flex-col gap-4 border border-edge p-5 sm:p-7">
        <div className="flex items-center gap-3">
          <Orb color="var(--c-mint)" size={56} />
          <h1 className="font-display text-4xl sm:text-5xl">Pair offline</h1>
        </div>
        <p className="text-muted">
          Two devices on the same Wi-Fi, no internet needed. You trade three QR codes, and the room
          code still protects the connection.
        </p>
        <button
          onClick={() => startOffline('host', newCode())}
          className="btn tone-violet !rounded-[1.4rem] py-4 text-2xl"
        >
          Start here, I’ll show the code
        </button>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const code = parseCode(text);
            if (code) startOffline('guest', code);
            else setError('That doesn’t look like a Bloop code. It’s word-number-word.');
          }}
          className="flex flex-col gap-3"
        >
          <label
            htmlFor="offline-code"
            className="text-sm font-extrabold uppercase tracking-widest text-muted"
          >
            Or enter the code from the other device
          </label>
          <input
            id="offline-code"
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
          <button className="btn tone-cyan !rounded-[1.4rem] py-3 text-2xl">Continue</button>
        </form>
      </div>
    </main>
  );
}

const STEPS: Record<Role, string[]> = {
  host: [
    'Show this code to the other device. It scans it, then shows you a code back.',
    'Almost done: let the other device scan this last code.',
  ],
  guest: [
    'Scan the code on the first device, or paste its text.',
    'Now show this code to the first device, then scan the one it shows you.',
    'Connecting…',
  ],
};

/** Offline pairing, the three-code exchange. Shown in the room until the other device is connected. */
export function OfflinePair({ mesh, role }: { mesh: Mesh; role: Role }) {
  const [phase, setPhase] = useState(0);
  const [out, setOut] = useState('');
  const [error, setError] = useState('');
  const [scanning, setScanning] = useState(false);
  const [text, setText] = useState('');
  const busy = useRef(false);

  // The host's first code is ready as soon as its PAKE message is made.
  useEffect(() => {
    if (role === 'host') void mesh.offlineNext().then(setOut);
  }, [mesh, role]);

  const wantsInput = role === 'host' ? phase === 0 : phase <= 1;

  async function accept(raw: string) {
    if (busy.current || !raw.trim()) return;
    busy.current = true;
    setError('');
    try {
      const next = await mesh.offlineAccept(raw);
      const last = role === 'guest' && phase === 1;
      if (!next && !last) throw new Error('empty');
      setOut(next);
      setPhase(phase + 1);
      setText('');
      setScanning(false);
    } catch {
      setError('That code didn’t work. Check it came from the other device and try again.');
    } finally {
      busy.current = false;
    }
  }

  return (
    <section
      data-testid="offline-pair"
      className="surface flex flex-col gap-4 border border-edge p-5"
    >
      <h2 className="flex items-center gap-2 font-display text-2xl">
        <WifiOff size={22} /> Pair offline · step {Math.min(phase + 1, STEPS[role].length)} of{' '}
        {STEPS[role].length}
      </h2>
      <p className="font-bold">{STEPS[role][Math.min(phase, STEPS[role].length - 1)]}</p>
      {out && <ShowCode payload={out} />}
      {wantsInput && (
        <div className="flex flex-col gap-3">
          <label
            htmlFor="offline-in"
            className="text-sm font-extrabold uppercase tracking-widest text-muted"
          >
            Code from the other device
          </label>
          <textarea
            id="offline-in"
            data-testid="offline-in"
            rows={2}
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder="bloop1:…"
            className="rounded-xl border border-line bg-bg px-4 py-3 font-mono text-sm text-text outline-none placeholder:text-muted focus:border-violet"
          />
          <div className="flex flex-wrap gap-2">
            <button onClick={() => accept(text)} className="btn tone-violet">
              Continue
            </button>
            <button onClick={() => setScanning((s) => !s)} className="btn btn-quiet">
              <Camera size={18} /> {scanning ? 'Stop scanning' : 'Scan with camera'}
            </button>
          </div>
          {scanning && <Scanner onResult={accept} onError={setError} />}
        </div>
      )}
      {error && (
        <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold text-text">
          {error}
        </p>
      )}
    </section>
  );
}

function ShowCode({ payload }: { payload: string }) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    // Dark on white in both themes, with the lowest error correction so the code stays as coarse as possible.
    QRCode.toDataURL(payload, {
      width: 640,
      margin: 2,
      errorCorrectionLevel: 'L',
      color: { dark: '#16133a', light: '#ffffff' },
    }).then(setSrc, () => setSrc(''));
  }, [payload]);
  return (
    <div className="flex flex-col items-center gap-3">
      {src ? (
        <img
          src={src}
          alt="QR code to scan with the other device"
          className="w-full max-w-sm rounded-xl border border-edge"
        />
      ) : (
        <QrCode size={48} aria-hidden />
      )}
      <textarea
        readOnly
        data-testid="offline-out"
        aria-label="Pairing code as text"
        rows={2}
        value={payload}
        className="w-full rounded-xl border-2 border-line bg-bg px-3 py-2 font-mono text-xs text-text"
      />
      <CopyButton text={payload} label="Copy text" icon={<Copy size={18} />} />
    </div>
  );
}
