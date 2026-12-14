import { useEffect, useState } from 'react';
import { ArrowLeft, Paperclip, Rocket } from 'lucide-react';
import { boostLink, type BoostLink, type BoostView } from '../../platform/boost.ts';
import { pickNativeFiles } from '../../platform/nativeFiles.ts';
import { formatSize, ThemeToggle } from '../bits.tsx';

/**
 * "Boost speed": when files crawl through a relay (eduroam and other networks that keep devices
 * apart), the computer makes its own Wi-Fi network and a phone opens a page on it. Two QR codes:
 * join the network, then open the page. Files go both ways, end-to-end encrypted.
 */
export function Boost() {
  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5 sm:p-6">
      <div className="flex items-center justify-between">
        <button onClick={() => history.back()} className="btn btn-quiet">
          <ArrowLeft size={18} /> Back
        </button>
        <ThemeToggle />
      </div>
      <div className="surface flex flex-col gap-5 border border-edge p-5 sm:p-7">
        <h1 className="font-display text-4xl sm:text-5xl">Boost speed</h1>
        <BoostPanel />
      </div>
    </main>
  );
}

/** Boost's controls, for its screen and for the dialog a slow connection opens over a room. */
export function BoostPanel() {
  const link = boostLink();
  const [view, setView] = useState<BoostView>();
  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    void link?.status().then(setView);
  }, [link]);

  const run = (what: string, call: () => Promise<BoostView>) => {
    setBusy(what);
    setError(undefined);
    call()
      .then(setView)
      .catch((e: unknown) => setError(String(e)))
      .finally(() => setBusy(undefined));
  };

  let body: React.ReactNode;
  if (!link)
    body = (
      <p className="text-muted">
        Boost needs the bloop app on a computer: open it there, tap the slow connection, then Boost
        speed. It shows two codes. Scan the first with this phone’s camera to join the computer’s
        Wi-Fi, then the second to open the Boost page. Files then go at Wi-Fi speed, still
        end-to-end encrypted.
      </p>
    );
  else if (busy)
    body = (
      <p role="status" className="text-lg text-muted">
        {busy}
      </p>
    );
  else if (view?.on)
    body = (
      <Running view={view} link={link} onStop={() => run('Stopping Boost…', () => link.stop())} />
    );
  else
    body = (
      <div className="flex flex-col gap-4">
        <p className="text-muted">
          This computer makes its own Wi-Fi network and a small page on it. A phone joins the
          network and opens the page, with no app and no internet needed. Files go both ways,
          end-to-end encrypted.
        </p>
        <button
          className="btn tone-cyan !py-4 text-xl"
          onClick={() => run('Starting Boost…', () => link.start())}
        >
          <Rocket size={22} /> Start Boost
        </button>
      </div>
    );

  return (
    <div className="flex flex-col gap-5">
      {error && (
        <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
          {error}
        </p>
      )}
      {body}
    </div>
  );
}

function useQr(text: string | null): string {
  const [made, setMade] = useState<{ text: string; src: string }>();
  useEffect(() => {
    if (!text) return;
    // Dark on white in both themes: scanners need the contrast.
    void import('qrcode').then(({ default: QRCode }) =>
      QRCode.toDataURL(text, {
        width: 400,
        margin: 2,
        color: { dark: '#16133a', light: '#ffffff' },
      }).then((src) => setMade({ text, src })),
    );
  }, [text]);
  return made && made.text === text ? made.src : '';
}

function Running({ view, link, onStop }: { view: BoostView; link: BoostLink; onStop: () => void }) {
  const wifi = useQr(view.wifi);
  const page = useQr(view.link ?? view.lan);
  const [received, setReceived] = useState<string[]>([]);
  const [offered, setOffered] = useState<string>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    let stop = () => {};
    let live = true;
    void link
      .listen((e) => e.kind === 'received' && setReceived((all) => [...all, e.name]))
      .then((s) => (live ? (stop = s) : s()));
    return () => {
      live = false;
      stop();
    };
  }, [link]);

  const send = async () => {
    setError(undefined);
    const picked = await pickNativeFiles();
    if (!picked?.length) return;
    try {
      const { bytes } = await link.offer(picked.map((p) => p.path));
      setOffered(
        `${picked.length === 1 ? picked[0]!.name : `${picked.length} files`}, ${formatSize(bytes)}`,
      );
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="flex flex-col gap-5">
      {view.wifi ? (
        <Step n={1} title={`Join the Wi-Fi “${view.ssid}”`} src={wifi} alt="Wi-Fi code">
          Point the phone’s camera at this code and tap Join. Password:{' '}
          <span className="font-mono font-bold">{view.password}</span>
        </Step>
      ) : (
        <p className="rounded-xl bg-sunny/20 px-3 py-2 text-sm">
          This computer couldn’t make its own Wi-Fi network{view.note ? ` (${view.note})` : ''}.
          Boost still works if the phone is on the same Wi-Fi and that network lets devices see each
          other.
        </p>
      )}
      <Step n={view.wifi ? 2 : 1} title="Open the Boost page" src={page} alt="Boost page code">
        Then scan this code. The page sends and gets files; keep it open until they’re done.
      </Step>
      {view.link && view.lan && (
        <p className="text-sm text-muted">
          Already on the same Wi-Fi as this computer? If that network lets devices see each other,
          this link works without joining:{' '}
          <span className="break-all font-mono">{view.lan.split('#')[0]}</span> (the code above
          holds its key).
        </p>
      )}
      <button className="btn tone-violet self-start" onClick={() => void send()}>
        <Paperclip size={18} /> Send files to the phone
      </button>
      {offered && <p className="text-sm text-muted">Offered on the page: {offered}</p>}
      {error && (
        <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
          {error}
        </p>
      )}
      {received.length > 0 && (
        <ul className="flex flex-col gap-1 text-sm" aria-label="Received">
          {received.map((name, i) => (
            <li key={i}>Received {name}</li>
          ))}
        </ul>
      )}
      <button className="btn btn-quiet self-start" onClick={onStop}>
        Stop Boost
      </button>
    </div>
  );
}

function Step({
  n,
  title,
  src,
  alt,
  children,
}: {
  n: number;
  title: string;
  src: string;
  alt: string;
  children: React.ReactNode;
}) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="font-display text-xl">
        {n}. {title}
      </h2>
      <p className="text-sm text-muted">{children}</p>
      {src && <img src={src} alt={alt} className="w-full max-w-60 rounded-xl border border-edge" />}
    </section>
  );
}
