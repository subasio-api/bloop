import { useEffect } from 'react';
import { motion } from 'motion/react';
import { LogIn, Plus, WifiOff } from 'lucide-react';
import { newCode } from '@bloop/shared';
import { go, roomPath } from './nav.ts';
import { Orb, Logo, ThemeToggle } from './bits.tsx';

export function Home() {
  // Both buttons lead to a key exchange: fetch the room code and the wasm while the user decides.
  useEffect(() => {
    void import('./Room.tsx');
    void import('../lib/pake.ts').then((m) => m.preloadPake());
  }, []);
  return (
    <main className="relative mx-auto flex min-h-full max-w-4xl flex-col items-center justify-center gap-8 p-5 sm:gap-10 sm:p-8">
      {/* Big saturated band: the buttons straddle its lower edge. */}
      <div
        aria-hidden
        className="fixed inset-x-0 top-0 -z-10 h-[40vh] rounded-b-[3rem] border-b-[3px] border-edge"
        style={{
          background: 'linear-gradient(120deg, var(--band-from), var(--band-to))',
          boxShadow: 'var(--elev-lg)',
        }}
      />
      <ThemeToggle className="fixed right-4 top-4" />
      <motion.div
        initial={{ opacity: 0, y: -16 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ type: 'spring', stiffness: 400, damping: 22 }}
        className="flex items-center gap-3 rounded-full border-[3px] border-edge bg-card px-5 py-2 shadow-[var(--elev)]"
      >
        <Logo size={48} />
        <h1 className="font-display text-5xl text-text">Bloop</h1>
      </motion.div>
      <div className="grid w-full gap-5 sm:grid-cols-[1.25fr_1fr] sm:items-stretch">
        <BigButton
          tone="violet"
          icon={<Plus size={56} strokeWidth={3} />}
          label="Create Room"
          hint="Get a code to share"
          primary
          onClick={() => go(roomPath(newCode()), { create: true })}
        />
        <BigButton
          tone="cyan"
          icon={<LogIn size={44} strokeWidth={3} />}
          label="Join Room"
          hint="Type or scan a code"
          onClick={() => go('/join')}
        />
      </div>
      <button onClick={() => go('/offline')} className="btn btn-quiet">
        <WifiOff size={18} /> Pair offline
      </button>
      <div className="flex items-center gap-3 rounded-2xl bg-card px-4 py-3 text-center text-sm text-muted shadow-[var(--elev)]">
        <Orb color="var(--c-mint)" size={36} />
        <p>Files and messages go straight between devices, end-to-end encrypted.</p>
      </div>
    </main>
  );
}

function BigButton(p: {
  tone: string;
  icon: React.ReactNode;
  label: string;
  hint: string;
  primary?: boolean;
  onClick: () => void;
}) {
  return (
    <motion.button
      whileHover={{ scale: 1.03, rotate: p.primary ? -1 : 1 }}
      whileTap={{ scale: 0.97, y: 6 }}
      transition={{ type: 'spring', stiffness: 520, damping: 22 }}
      onClick={p.onClick}
      style={{ ['--depth' as string]: '10px' }}
      className={`btn tone-${p.tone} flex-col !gap-3 !rounded-[2rem] !border-[3px] ${p.primary ? 'min-h-56 text-5xl sm:min-h-72 sm:text-6xl' : 'min-h-40 text-4xl sm:min-h-72 sm:text-5xl'}`}
    >
      {p.icon}
      <span>{p.label}</span>
      <span className="font-sans text-base font-extrabold tracking-normal opacity-90">
        {p.hint}
      </span>
    </motion.button>
  );
}
