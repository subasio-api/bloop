import { useEffect, useReducer, useState } from 'react';
import { ArrowLeft, Camera, Radio, ScanLine } from 'lucide-react';
import { isNearbyCode, nearbyLink, type LinkView, type NearbyEvent } from '../../platform/nearby.ts';
import { go } from '../nav.ts';
import { ThemeToggle } from '../bits.tsx';
import { Orb } from '../Orb.tsx';
import { Scanner } from '../Scanner.tsx';
import { NearbyHosting } from './NearbyHosting.tsx';
import { NearbyLinked } from './NearbyLinked.tsx';
import { accepted, initial, onEvent, withView, type NearbyState } from './state.ts';

type Action = { view: LinkView } | { event: NearbyEvent } | { ticket: string; id: string };

function reduce(s: NearbyState, a: Action): NearbyState {
  if ('view' in a) return withView(s, a.view);
  if ('event' in a) return onEvent(s, a.event);
  return accepted(s, a.ticket, a.id);
}

/**
 * "Nearby": two devices with no shared network (or none at all). One makes its own Wi-Fi network and
 * shows a QR code; the other scans it, joins that network, and the two send files over it. When it
 * ends, the joining device goes back to its own network.
 */
export function Nearby() {
  const link = nearbyLink();
  const [state, dispatch] = useReducer(reduce, undefined, () => initial());
  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!link) return;
    let stop = () => {};
    let live = true;
    void link.listen((event) => dispatch({ event })).then((s) => (live ? (stop = s) : s()));
    void link.status().then((view) => live && dispatch({ view }));
    return () => {
      live = false;
      stop();
    };
  }, [link]);

  const run = (what: string, call: () => Promise<LinkView>) => {
    setBusy(what);
    setError(undefined);
    call()
      .then((view) => dispatch({ view }))
      .catch((e: unknown) => setError(String(e)))
      .finally(() => setBusy(undefined));
  };

  let body: React.ReactNode;
  if (!link)
    body = (
      <p className="text-muted">
        Nearby makes a Wi-Fi link between two devices, which a web page can’t do. Open the bloop app on
        this computer to use it.
      </p>
    );
  else if (busy) body = <p role="status" className="text-lg text-muted">{busy}</p>;
  else if (state.view.safety)
    body = (
      <NearbyLinked
        state={state}
        link={link}
        onAccepted={(ticket, id) => dispatch({ ticket, id })}
        onEnd={() => run('Ending Nearby…', () => link.end())}
      />
    );
  else if (state.view.role === 'hosting')
    body = <NearbyHosting view={state.view} onEnd={() => run('Ending Nearby…', () => link.end())} />;
  else
    body = (
      <Start
        ended={state.ended}
        onHost={() => run('Making a Nearby network…', () => link.host())}
        onJoin={(code) => run('Joining the Nearby network… This device leaves its own network for now.', () => link.join(code))}
      />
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
          <Orb color="var(--c-cyan)" size={56} />
          <h1 className="font-display text-4xl sm:text-5xl">Nearby</h1>
        </div>
        {error && (
          <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
            {error}
          </p>
        )}
        {body}
      </div>
    </main>
  );
}

function Start({ ended, onHost, onJoin }: { ended?: string; onHost: () => void; onJoin: (code: string) => void }) {
  const [text, setText] = useState('');
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string>();
  const use = (t: string) => {
    if (isNearbyCode(t)) onJoin(t);
    else setError('That isn’t a Nearby code. Scan the QR code on the other device’s Nearby screen.');
  };
  return (
    <div className="flex flex-col gap-5">
      {ended && (
        <p role="status" className="rounded-xl bg-mint/20 px-3 py-2 font-bold">
          {ended}
        </p>
      )}
      <p className="text-muted">
        For two devices in the same place with no network they share. One makes a Wi-Fi network, the
        other scans its code and joins. Files stay end-to-end encrypted.
      </p>
      <button className="btn tone-cyan !py-4 text-xl" onClick={onHost}>
        <Radio size={22} /> Make a Nearby network
      </button>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          use(text);
        }}
        className="flex flex-col gap-3"
      >
        <label htmlFor="nearby-code" className="text-sm font-extrabold uppercase tracking-widest text-muted">
          Or join one
        </label>
        <input
          id="nearby-code"
          autoCapitalize="characters"
          autoComplete="off"
          spellCheck={false}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Paste the code"
          className="rounded-xl border border-line bg-bg px-5 py-3 font-mono text-sm text-text outline-none placeholder:text-muted focus:border-cyan"
        />
        {error && (
          <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold text-text">
            {error}
          </p>
        )}
        <div className="flex flex-wrap gap-3">
          <button className="btn tone-violet">
            <ScanLine size={18} /> Join
          </button>
          <button type="button" onClick={() => setScanning((s) => !s)} className="btn btn-quiet">
            <Camera size={18} /> {scanning ? 'Stop scanning' : 'Scan their QR code'}
          </button>
        </div>
      </form>
      {scanning && <Scanner onResult={use} onError={setError} />}
    </div>
  );
}
