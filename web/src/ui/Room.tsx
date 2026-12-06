import { useEffect } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Copy, LogOut, QrCode, ShieldCheck, Smartphone } from 'lucide-react';
import { formatCode, newCode, roomLink, type RoomCode } from '@bloop/shared';
import { Mesh } from '../mesh.ts';
import { identity } from '../lib/identity.ts';
import { KIND_NAMES, deviceKind, isIOS } from '../lib/env.ts';
import { patch, useBloop, type RoomError } from '../store.ts';
import { Logo } from './bits.tsx';
import { current } from './hooks.ts';
import { go, roomPath } from './nav.ts';
import { People } from './People.tsx';
import { SendBox } from './SendBox.tsx';
import { Inbox } from './Inbox.tsx';
import { Chat } from './Chat.tsx';
import { JoinToast } from './JoinToast.tsx';
import { QrDialog } from './QrDialog.tsx';
import { CopyButton } from './CopyButton.tsx';

const ERRORS: Record<RoomError, string> = {
  'no-room': 'There’s no room with that code. Check the number, or ask for a new code.',
  taken: 'That room is busy. Making a new one…',
  locked: 'This room is locked after too many wrong codes. Create a new room.',
  full: 'This room is full (10 devices).',
  kicked: 'That code doesn’t match this room.',
  'wrong-code': 'That code doesn’t match this room. Check the two words.',
  idle: 'This room closed after 30 minutes with no activity.',
  offline: 'You’re offline. Joining a room needs the internet.',
  tampered: 'A device failed the security check, so Bloop stopped connecting to it.',
};

export function Room({ code, create }: { code: RoomCode; create: boolean }) {
  const { status, error, peers, sending, inbox } = useBloop();
  const link = roomLink(location.origin, code);

  useEffect(() => {
    let mesh: Mesh | undefined;
    let cancelled = false;
    if (!navigator.onLine) patch({ status: 'error', error: 'offline' });
    else
      identity().then((id) => {
        if (cancelled) return;
        const kind = deviceKind();
        mesh = current.mesh = new Mesh(code, create, id, { name: KIND_NAMES[kind], kind });
        (window as unknown as { __bloop: Mesh }).__bloop = mesh;
      });
    return () => {
      cancelled = true;
      mesh?.leave();
      current.mesh = undefined;
      patch({ status: 'idle', error: undefined });
    };
  }, [code, create]);

  useEffect(() => {
    // Two creators drew the same number: quietly draw a new code.
    if (create && error === 'taken') go(roomPath(newCode()), { create: true }, true);
    // Reloading this page should rejoin, not try to create the room again.
    if (status === 'open' && history.state?.create) history.replaceState({ create: false }, '');
  }, [create, error, status]);

  const others = Object.values(peers);
  const busy = Object.keys(sending).length > 0 || inbox.some((i) => i.file?.status === 'receiving');

  return (
    <div className="flex min-h-full flex-col lg:h-full lg:flex-row">
      <main className="flex flex-1 flex-col gap-6 overflow-y-auto p-4 pb-24 sm:p-8 lg:pb-8">
        <header className="flex flex-wrap items-center gap-4">
          <button onClick={() => go('/')} aria-label="Home"><Logo size={40} /></button>
          <div>
            <div className="text-xs font-medium uppercase tracking-widest text-muted">Room code</div>
            <div data-testid="room-code" className="font-display text-3xl font-bold tracking-tight sm:text-4xl">{formatCode(code)}</div>
          </div>
          <div className="ml-auto flex flex-wrap gap-2">
            <CopyButton text={link} label="Copy link" icon={<Copy size={18} />} />
            <QrDialog link={link}>
              <button className="flex items-center gap-2 rounded-xl border border-line px-3 py-2 hover:border-cyan"><QrCode size={18} /> QR</button>
            </QrDialog>
            <button onClick={() => go('/')} className="flex items-center gap-2 rounded-xl border border-line px-3 py-2 hover:border-coral"><LogOut size={18} /> Leave</button>
          </div>
        </header>

        <AnimatePresence>
          {status === 'error' && error && (
            <motion.div initial={{ opacity: 0, y: -8 }} animate={{ opacity: 1, y: 0 }} role="alert" className="rounded-2xl border border-coral/60 bg-coral/10 p-5">
              <p className="text-lg">{ERRORS[error]}</p>
              <div className="mt-3 flex gap-3">
                <button onClick={() => go(roomPath(newCode()), { create: true })} className="rounded-xl bg-violet px-4 py-2 font-semibold">Create a room</button>
                <button onClick={() => go('/join')} className="rounded-xl border border-line px-4 py-2">Join another</button>
              </div>
            </motion.div>
          )}
          {status !== 'error' && error === 'tampered' && <p role="alert" className="rounded-2xl bg-coral/10 p-4 text-coral">{ERRORS.tampered}</p>}
          {status === 'connecting' && <Pulse text="Connecting to the room…" />}
          {status === 'open' && others.length === 0 && <Pulse text="Waiting for someone to join. Share the code, link or QR code." />}
          {busy && isIOS(deviceKind()) && (
            <p className="flex items-center gap-2 rounded-2xl bg-lime/15 p-4 text-lime"><Smartphone size={18} /> Keep Bloop open on screen until the transfer finishes.</p>
          )}
        </AnimatePresence>

        <People />
        <SendBox />
        <Inbox />
        <p className="mt-auto flex items-center gap-2 text-xs text-muted">
          <ShieldCheck size={14} /> End-to-end encrypted. If the four emojis on a card match the ones on that device, the connection is verified.
        </p>
      </main>
      <Chat />
      <JoinToast />
    </div>
  );
}

function Pulse({ text }: { text: string }) {
  return (
    <motion.p initial={{ opacity: 0 }} animate={{ opacity: [0.5, 1, 0.5] }} transition={{ duration: 2, repeat: Infinity }} className="rounded-2xl border border-line bg-panel/60 p-4 text-muted">
      {text}
    </motion.p>
  );
}
