import { useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import {
  Copy,
  Files,
  Lock,
  LockOpen,
  LogOut,
  MessageCircle,
  QrCode,
  ShieldCheck,
  Smartphone,
  Users,
} from 'lucide-react';
import { formatCode, newCode, roomLink, type RoomCode } from '@bloop/shared';
import { Mesh } from '../mesh.ts';
import { identity } from '../lib/identity.ts';
import { perf } from '../lib/perf.ts';
import { KIND_NAMES, deviceKind, isIOS } from '../lib/env.ts';
import { patch, useBloop, type RoomError } from '../store.ts';
import { ReduceToggle, SoundToggle, ThemeToggle, Wordmark } from './bits.tsx';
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
import { LinkDevice } from './LinkDevice.tsx';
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
  // Phones show one section at a time; desktop shows them all and ignores this.
  const [tab, setTab] = useState<Tab>('room');
  const newFiles = useUnread(
    useBloop((s) => s.inbox.length + s.transferErrors.length),
    tab === 'files',
  );
  const newChat = useUnread(
    useBloop((s) => s.chat.filter((m) => m.from !== s.me?.key).length),
    tab === 'chat',
  );
  const invited = useBloop((s) => s.game?.phase === 'invited');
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
    <div className="flex h-dvh flex-col lg:flex-row">
      <main
        className={`flex min-h-0 flex-col gap-3 p-3 lg:flex-1 lg:overflow-y-auto lg:p-4 ${tab === 'chat' ? '' : 'max-lg:flex-1'}`}
      >
        {/* Desktop: everything needed to send fits one screen, with the top of the feed below it. */}
        <div
          className={`contents lg:flex lg:shrink-0 lg:flex-col lg:gap-3 ${empty ? 'lg:min-h-[calc(100%-5rem)]' : ''}`}
        >
          <div
            className={`flex flex-col gap-3 max-lg:order-1 lg:flex-1 ${tab === 'room' ? 'max-lg:min-h-0 max-lg:flex-1 max-lg:overflow-y-auto' : 'max-lg:shrink-0'}`}
          >
            <header
              data-testid="room-header"
              className={`flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-line bg-card p-2 shadow-[var(--elev)] sm:px-3 ${tab === 'chat' ? 'max-lg:hidden' : ''}`}
            >
              <button
                onClick={() => go('/')}
                aria-label="bloop home"
                className="order-1 min-h-11 rounded-xl px-1"
              >
                <Wordmark className="text-3xl" />
              </button>
              <div className="order-2 ml-auto flex gap-2 sm:order-4 sm:ml-0">
                <SoundToggle />
                <ReduceToggle />
                <ThemeToggle />
              </div>
              <div className="order-3 w-full sm:order-2 sm:w-auto">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-[13px] font-medium text-muted">Room</span>
                  {!empty && (
                    <span className="flex items-center gap-1.5" aria-hidden>
                      <CodeTile text={w1} />
                      <CodeTile text={num} />
                      <CodeTile text={w2} />
                    </span>
                  )}
                </div>
                <div className="mt-1 flex flex-wrap items-center gap-x-3 text-[13px]">
                  <span className="flex items-center gap-1 font-medium text-text">
                    <Lock size={13} aria-hidden /> End-to-end encrypted
                  </span>
                  <p data-testid="status" className="text-muted">
                    {locked ? 'Locked · ' : ''}Encrypted · {connected} connected
                  </p>
                </div>
                <span data-testid="room-code" className="sr-only">
                  {formatCode(code)}
                </span>
              </div>
              <div className="order-4 flex flex-wrap gap-2 sm:order-3 sm:ml-auto">
                {!offline && !empty && (
                  <>
                    <CopyButton
                      text={link}
                      label="Copy link"
                      icon={<Copy size={18} />}
                      labelClass="max-sm:sr-only"
                    />
                    <QrDialog link={link}>
                      <button className="btn btn-quiet" title="Show a QR code to join">
                        <QrCode size={18} /> <span className={COMPACT}>QR</span>
                      </button>
                    </QrDialog>
                    <LinkDevice labelClass={COMPACT} />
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
                    <span className={COMPACT}>{locked ? 'Unlock room' : 'Lock room'}</span>
                  </button>
                )}
                <button onClick={() => go('/')} className="btn btn-quiet" title="Leave the room">
                  <LogOut size={18} /> <span className={COMPACT}>Leave</span>
                </button>
              </div>
            </header>

            <AnimatePresence>
              {status === 'error' && error && (
                <motion.div
                  initial={{ opacity: 0, y: -8 }}
                  animate={{ opacity: 1, y: 0 }}
                  role="alert"
                  className="surface border border-coral p-5"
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
                <p role="alert" className="surface border border-coral p-4 font-bold">
                  {ERRORS.tampered}
                </p>
              )}
              {warning && (
                <motion.p
                  initial={{ opacity: 0, y: -8 }}
                  animate={{ opacity: 1, y: 0 }}
                  role="alert"
                  data-testid="warning"
                  className="surface border border-coral p-4 font-bold"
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
                <p
                  data-testid="waiting"
                  role="status"
                  className="surface border border-edge p-4 font-bold"
                >
                  Waiting for the person who made this room to let you in…
                </p>
              )}
              {joinRequests.map((r) => (
                <div
                  key={r.id}
                  data-testid="join-request"
                  role="alertdialog"
                  aria-label={`${r.name} wants to join`}
                  className="surface flex flex-wrap items-center gap-3 border border-violet p-4"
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
                <p className="flex items-center gap-2 rounded-xl bg-lime p-4 font-bold text-on-lime">
                  <Smartphone size={18} /> Keep Bloop open on screen until the transfer finishes.
                </p>
              )}
            </AnimatePresence>

            {offline &&
              mesh &&
              status === 'open' &&
              !others.some((p) => p.state === 'connected') && (
                <OfflinePair mesh={mesh} role={offline} />
              )}
            <div
              className={`flex shrink-0 flex-col gap-3 lg:flex-1 lg:shrink ${tab === 'room' ? '' : 'max-lg:hidden'}`}
            >
              {empty ? (
                <EmptyRoom link={link} tiles={[w1, num, w2]} />
              ) : (
                <>
                  {others.some((p) => p.state === 'connected') && <FirstVisitHint />}
                  <People />
                </>
              )}
            </div>
          </div>
          {!empty && (
            <div className={`shrink-0 max-lg:order-3 ${tab === 'chat' ? 'max-lg:hidden' : ''}`}>
              <SendBox />
            </div>
          )}
        </div>
        <div
          className={`flex flex-col gap-3 max-lg:order-2 ${tab === 'files' ? 'max-lg:min-h-0 max-lg:flex-1 max-lg:overflow-y-auto' : 'max-lg:hidden'}`}
        >
          <TransferErrors />
          <Inbox />
          <p className="flex items-center gap-2 text-xs text-muted">
            <ShieldCheck size={14} className="shrink-0" /> End-to-end encrypted. If the four fruits
            on a card match the ones on that device, the connection is verified.
          </p>
        </div>
      </main>
      <Chat active={tab === 'chat'} />
      <nav
        aria-label="Sections"
        className="flex shrink-0 border-t border-line bg-card pb-[env(safe-area-inset-bottom)] lg:hidden"
      >
        {(
          [
            ['room', 'Room', Users, invited ? 1 : 0],
            ['files', 'Files', Files, newFiles],
            ['chat', 'Chat', MessageCircle, newChat],
          ] as const
        ).map(([id, label, Icon, badge]) => (
          <button
            key={id}
            onClick={() => setTab(id)}
            aria-current={tab === id ? 'page' : undefined}
            className={`flex min-h-14 flex-1 items-center justify-center gap-2 border-t-2 text-sm font-bold ${tab === id ? 'border-violet text-text' : 'border-transparent text-muted'}`}
          >
            <Icon size={20} aria-hidden />
            {label}
            {badge > 0 && (
              <span className="rounded-full bg-coral px-1.5 text-xs text-on-coral">
                {badge}
                <span className="sr-only"> new</span>
              </span>
            )}
          </button>
        ))}
      </nav>
      <JoinToast />
      <DropAnywhere />
    </div>
  );
}

type Tab = 'room' | 'files' | 'chat';

/** Header button words that make way for the icon on phones and laptop-width desktops. */
const COMPACT = 'max-sm:sr-only lg:max-2xl:sr-only';

/** How many of `count` arrived since this section was last on screen. */
function useUnread(count: number, viewing: boolean) {
  const [seen, setSeen] = useState(0);
  if (seen !== count && (viewing || seen > count)) setSeen(count);
  return viewing ? 0 : Math.max(0, count - seen);
}

function CodeTile({ text, big = false }: { text: string; big?: boolean }) {
  return (
    <span
      className={`rounded-lg bg-bg2 font-bold tracking-tight text-text ${big ? 'px-4 py-2 text-3xl' : 'px-2.5 py-1 text-lg sm:text-xl'}`}
    >
      {text}
    </span>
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
      className="surface mx-auto my-auto flex w-full max-w-2xl flex-col items-center gap-5 border border-edge p-6 text-center sm:p-10"
    >
      <h1 className="font-display text-[28px] leading-tight">
        Share this code to bring someone in
      </h1>
      <div className="flex flex-wrap items-center justify-center gap-2 sm:gap-3" aria-hidden>
        <CodeTile big text={tiles[0]} />
        <CodeTile big text={tiles[1]} />
        <CodeTile big text={tiles[2]} />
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
  const sent = useBloop((s) => s.sentOnce);
  useEffect(() => {
    // Seen as soon as it appears, so it never comes back after a reload.
    if (show)
      try {
        localStorage.setItem(HINT_KEY, '1');
      } catch {
        /* blocked: it just won't be remembered */
      }
  }, [show]);
  if (!show || sent) return null;
  const steps = ['Share the code', 'Tap someone to pick them', 'Drop a file or type to send'];
  return (
    <aside
      aria-label="How it works"
      data-testid="first-hint"
      className="surface flex flex-wrap items-center gap-x-5 gap-y-2 border-2 border-dashed border-violet px-3 py-1 text-sm font-bold"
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
