import { useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Copy, Lock, LockOpen, LogOut, QrCode, ShieldCheck, Smartphone } from 'lucide-react';
import { formatCode, newCode, roomLink, type RoomCode } from '@bloop/shared';
import { Mesh } from '../mesh.ts';
import { identity } from '../lib/identity.ts';
import { perf } from '../lib/perf.ts';
import { KIND_NAMES, deviceKind, isIOS } from '../lib/env.ts';
import { patch, useBloop, type RoomError } from '../store.ts';
import { Logo, SoundToggle, ThemeToggle } from './bits.tsx';
import { play } from '../lib/sound.ts';
import { current } from './hooks.ts';
import { go, roomPath } from './nav.ts';
import { People } from './People.tsx';
import { SendBox } from './SendBox.tsx';
import { Inbox } from './Inbox.tsx';
import { TransferErrors } from './TransferErrors.tsx';
import { Chat } from './Chat.tsx';
import { JoinToast } from './JoinToast.tsx';
import { QrDialog } from './QrDialog.tsx';
import { CopyButton } from './CopyButton.tsx';
import { DropAnywhere } from './DropAnywhere.tsx';
import { OfflinePair } from './Offline.tsx';

const ERRORS: Record<RoomError, string> = {
  'no-room': 'There’s no room with that code. Check the number, or ask for a new code.',
  taken: 'That room is busy. Making a new one…',
  'room-locked': 'This room is locked. Ask the person who made it to unlock it.',
  locked: 'This room is locked after too many wrong codes. Create a new room.',
  full: 'This room is full (10 devices).',
  kicked: 'That code doesn’t match this room.',
  'wrong-code': 'That code doesn’t match this room. Check the two words.',
  idle: 'This room closed after 30 minutes with no activity.',
  denied: 'The person who made this room didn’t let you in.',
  'rate-limited': 'Too many tries from this network. Wait a minute, then try again.',
  offline: 'You’re offline. Joining a room needs the internet.',
  tampered: 'Bloop couldn’t confirm one device is safe, so it didn’t connect to it.',
  unsupported:
    'This browser can’t connect devices directly. Try a current Chrome, Edge, Firefox or Safari.',
};

export function Room({
  code,
  create,
  offline,
}: {
  code: RoomCode;
  create: boolean;
  /** Pairing over QR codes with no server; the value says which side of the exchange this device is. */
  offline?: 'host' | 'guest';
}) {
  const { status, error, peers, sending, inbox, warning, host, locked, waiting, joinRequests } =
    useBloop();
  const [mesh, setMesh] = useState<Mesh>();
  const link = roomLink(location.origin, code);

  useEffect(() => {
    let mesh: Mesh | undefined;
    let cancelled = false;
    if (!offline && !navigator.onLine) patch({ status: 'error', error: 'offline' });
    else
      identity().then((id) => {
        if (cancelled) return;
        const kind = deviceKind();
        mesh = current.mesh = new Mesh(code, create, id, { name: KIND_NAMES[kind], kind }, offline);
        (window as unknown as { __bloop: Mesh }).__bloop = mesh;
        setMesh(mesh);
        perf.roomShown();
      });
    return () => {
      cancelled = true;
      mesh?.leave();
      current.mesh = undefined;
      setMesh(undefined);
      patch({ status: 'idle', error: undefined });
    };
  }, [code, create, offline]);

  useEffect(() => {
    // Two creators drew the same number: quietly draw a new code.
    if (create && error === 'taken') go(roomPath(newCode()), { create: true }, true);
    // Reloading this page should rejoin, not try to create the room again.
    if (status === 'open' && history.state?.create) history.replaceState({ create: false }, '');
  }, [create, error, status]);

  const myScore = useBloop((s) => s.game?.scores[current.mesh?.id.key ?? ''] ?? 0);
  const lastScore = useRef(myScore);
  useEffect(() => {
    if (myScore > lastScore.current) play('win');
    lastScore.current = myScore;
  }, [myScore]);

  const others = Object.values(peers).filter((p) => !p.held);
  const connected = others.filter((p) => p.state === 'connected').length + 1;
  const busy = Object.keys(sending).length > 0 || inbox.some((i) => i.file?.status === 'receiving');
  const [w1, num, w2] = formatCode(code).split('-');
  const empty = status === 'open' && others.length === 0 && !offline && !waiting;

  return (
    <div className="flex min-h-full flex-col lg:h-full lg:flex-row">
      <main className="flex flex-1 flex-col gap-5 overflow-y-auto p-3 pb-24 sm:p-6 lg:pb-6">
        <header
          className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-[1.75rem] border-[3px] border-edge p-3 sm:p-4"
          style={{
            background: 'linear-gradient(120deg, var(--band-from), var(--band-to))',
            boxShadow: 'var(--elev-lg)',
          }}
        >
          <button
            onClick={() => go('/')}
            aria-label="Home"
            className="order-1 rounded-2xl bg-card p-1"
          >
            <Logo size={44} />
          </button>
          <div className="order-2 ml-auto flex gap-2 sm:order-4 sm:ml-0 sm:flex-col">
            <SoundToggle />
            <ThemeToggle />
          </div>
          <div className="order-3 w-full sm:order-2 sm:w-auto">
            <div className="mb-1 w-fit rounded-full bg-card px-2.5 py-0.5 text-xs font-extrabold uppercase tracking-widest text-text">
              Room code
            </div>
            {!empty && (
              <div className="flex items-center gap-1.5 sm:gap-2" aria-hidden>
                <CodeTile tone="pink" text={w1} />
                <CodeTile tone="sunny" text={num} />
                <CodeTile tone="lime" text={w2} />
              </div>
            )}
            <p
              data-testid="status"
              className="mt-1 flex w-fit items-center gap-1.5 rounded-full bg-card px-2.5 py-0.5 text-xs font-extrabold text-text"
            >
              <Lock size={12} aria-hidden />
              {locked ? 'Locked · ' : ''}Encrypted · {connected} connected
            </p>
            <span data-testid="room-code" className="sr-only">
              {formatCode(code)}
            </span>
          </div>
          <div className="order-4 flex flex-wrap gap-2 sm:order-3 sm:ml-auto">
            {!offline && !empty && (
              <>
                <CopyButton text={link} label="Copy link" icon={<Copy size={18} />} />
                <QrDialog link={link}>
                  <button className="btn btn-quiet">
                    <QrCode size={18} /> QR
                  </button>
                </QrDialog>
              </>
            )}
            {host && !offline && (
              <button
                onClick={() => mesh?.setLocked(!locked)}
                aria-pressed={locked}
                title={locked ? 'Let new devices join again' : 'Stop new devices from joining'}
                className="btn btn-quiet"
              >
                {locked ? <LockOpen size={18} /> : <Lock size={18} />}{' '}
                {locked ? 'Unlock room' : 'Lock room'}
              </button>
            )}
            <button onClick={() => go('/')} className="btn btn-quiet">
              <LogOut size={18} /> Leave
            </button>
          </div>
        </header>

        <AnimatePresence>
          {status === 'error' && error && (
            <motion.div
              initial={{ opacity: 0, y: -8 }}
              animate={{ opacity: 1, y: 0 }}
              role="alert"
              className="surface border-[3px] border-coral p-5"
            >
              <p className="text-lg font-bold">{ERRORS[error]}</p>
              <div className="mt-3 flex gap-3">
                <button
                  onClick={() => go(roomPath(newCode()), { create: true })}
                  className="btn tone-violet"
                >
                  Create a room
                </button>
                <button onClick={() => go('/join')} className="btn btn-quiet">
                  Join another
                </button>
              </div>
            </motion.div>
          )}
          {status !== 'error' && error === 'tampered' && (
            <p role="alert" className="surface border-[3px] border-coral p-4 font-bold">
              {ERRORS.tampered}
            </p>
          )}
          {warning && (
            <motion.p
              initial={{ opacity: 0, y: -8 }}
              animate={{ opacity: 1, y: 0 }}
              role="alert"
              data-testid="warning"
              className="surface border-[3px] border-coral p-4 font-bold"
            >
              {warning}
              <button
                className="btn btn-quiet ml-3 !py-1"
                onClick={() => patch({ warning: undefined })}
              >
                Dismiss
              </button>
            </motion.p>
          )}
          {status === 'connecting' && <Pulse text="Connecting to the room…" />}
          {waiting && status === 'open' && (
            <p data-testid="waiting" role="status" className="surface border-[3px] border-edge p-4 font-bold">
              Waiting for the person who made this room to let you in…
            </p>
          )}
          {joinRequests.map((r) => (
            <div
              key={r.id}
              data-testid="join-request"
              role="alertdialog"
              aria-label={`${r.name} wants to join`}
              className="surface flex flex-wrap items-center gap-3 border-[3px] border-violet p-4"
            >
              <p className="min-w-0 flex-1 text-lg font-bold">
                <span className="break-words">{r.name}</span> wants to join.
              </p>
              <button onClick={() => mesh?.allow(r.id)} className="btn tone-violet">
                Allow
              </button>
              <button onClick={() => mesh?.deny(r.id)} className="btn btn-quiet">
                Deny
              </button>
            </div>
          ))}
          {busy && isIOS(deviceKind()) && (
            <p className="flex items-center gap-2 rounded-2xl bg-lime p-4 font-bold text-on-lime">
              <Smartphone size={18} /> Keep Bloop open on screen until the transfer finishes.
            </p>
          )}
        </AnimatePresence>

        {offline && mesh && status === 'open' && !others.some((p) => p.state === 'connected') && (
          <OfflinePair mesh={mesh} role={offline} />
        )}
        {empty ? (
          <EmptyRoom link={link} tiles={[w1, num, w2]} />
        ) : (
          <>
            {others.some((p) => p.state === 'connected') && <FirstVisitHint />}
            <People />
            <SendBox />
          </>
        )}
        <TransferErrors />
        <Inbox />
        <p className="mt-auto flex items-center gap-2 text-xs text-muted">
          <ShieldCheck size={14} className="shrink-0" /> End-to-end encrypted. If the four fruits on
          a card match the ones on that device, the connection is verified.
        </p>
      </main>
      <Chat />
      <JoinToast />
      <DropAnywhere />
    </div>
  );
}

function CodeTile({ tone, text }: { tone: string; text: string }) {
  return (
    <motion.span
      initial={{ y: -14, opacity: 0, rotate: -6 }}
      animate={{ y: 0, opacity: 1, rotate: 0 }}
      transition={{ type: 'spring', stiffness: 500, damping: 18 }}
      className={`tone-${tone} rounded-2xl border-[3px] border-edge bg-[var(--tone)] px-3 py-1 font-display text-2xl text-[var(--on)] shadow-[0_4px_0_var(--outline)] sm:px-4 sm:text-4xl`}
    >
      {text}
    </motion.span>
  );
}

function Pulse({ text }: { text: string }) {
  return (
    <motion.p
      initial={{ opacity: 0 }}
      animate={{ opacity: [0.6, 1, 0.6] }}
      transition={{ duration: 2, repeat: Infinity }}
      className="surface border-2 border-dashed border-line p-4 font-bold text-muted"
    >
      {text}
    </motion.p>
  );
}

/** Nobody else is here yet: the code is the only thing on screen. */
function EmptyRoom({ link, tiles }: { link: string; tiles: string[] }) {
  return (
    <section
      aria-label="Invite someone"
      className="surface mx-auto my-auto flex w-full max-w-2xl flex-col items-center gap-5 border-[3px] border-edge p-6 text-center sm:p-10"
    >
      <h1 className="font-display text-3xl sm:text-5xl">Share this code to bring someone in</h1>
      <div className="flex flex-wrap items-center justify-center gap-2 sm:gap-3" aria-hidden>
        <CodeTile tone="pink" text={tiles[0]} />
        <CodeTile tone="sunny" text={tiles[1]} />
        <CodeTile tone="lime" text={tiles[2]} />
      </div>
      <div className="flex flex-wrap justify-center gap-3">
        <CopyButton text={link} label="Copy link" icon={<Copy size={18} />} />
        <QrDialog link={link}>
          <button className="btn btn-quiet">
            <QrCode size={18} /> QR
          </button>
        </QrDialog>
      </div>
      <Pulse text="Waiting for someone to join…" />
    </section>
  );
}

const HINT_KEY = 'bloop-hint-seen';
const seenHint = () => {
  try {
    return localStorage.getItem(HINT_KEY) === '1';
  } catch {
    return true;
  }
};

/** Three short steps, shown on the very first visit only. */
function FirstVisitHint() {
  const [show, setShow] = useState(() => !seenHint());
  useEffect(() => {
    // Seen as soon as it appears, so it never comes back after a reload.
    if (show)
      try {
        localStorage.setItem(HINT_KEY, '1');
      } catch {
        /* blocked: it just won't be remembered */
      }
  }, [show]);
  if (!show) return null;
  const steps = ['Share the code', 'Tap someone to pick them', 'Drop a file or type to send'];
  return (
    <aside
      aria-label="How it works"
      data-testid="first-hint"
      className="surface flex flex-wrap items-center gap-x-5 gap-y-2 border-2 border-dashed border-violet p-3 text-sm font-bold"
    >
      <ol className="flex flex-1 flex-wrap gap-x-5 gap-y-1">
        {steps.map((s, i) => (
          <li key={s} className="flex items-center gap-2">
            <span className="grid h-6 w-6 place-items-center rounded-full bg-violet text-xs text-on-violet">
              {i + 1}
            </span>
            {s}
          </li>
        ))}
      </ol>
      <button onClick={() => setShow(false)} className="btn btn-quiet !py-1">
        Got it
      </button>
    </aside>
  );
}
