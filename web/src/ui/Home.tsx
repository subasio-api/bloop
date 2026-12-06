import { motion } from 'motion/react';
import { LogIn, Plus } from 'lucide-react';
import { newCode } from '@bloop/shared';
import { go, roomPath } from './nav.ts';
import { Logo } from './bits.tsx';

export function Home() {
  return (
    <main className="mx-auto flex min-h-full max-w-3xl flex-col items-center justify-center gap-10 p-6">
      <div className="flex items-center gap-3">
        <Logo />
        <h1 className="font-display text-4xl font-bold tracking-tight">Bloop</h1>
      </div>
      <div className="grid w-full gap-5 sm:grid-cols-2">
        <BigButton color="from-violet to-coral" icon={<Plus size={40} />} label="Create Room" onClick={() => go(roomPath(newCode()), { create: true })} />
        <BigButton color="from-cyan to-lime" icon={<LogIn size={40} />} label="Join Room" onClick={() => go('/join')} />
      </div>
      <p className="text-center text-sm text-muted">Files and messages go straight between devices, end-to-end encrypted.</p>
    </main>
  );
}

function BigButton(p: { color: string; icon: React.ReactNode; label: string; onClick: () => void }) {
  return (
    <motion.button
      whileHover={{ scale: 1.03 }}
      whileTap={{ scale: 0.97 }}
      transition={{ type: 'spring', stiffness: 400, damping: 20 }}
      onClick={p.onClick}
      className={`flex aspect-[4/3] flex-col items-center justify-center gap-4 rounded-[2rem] bg-gradient-to-br ${p.color} font-display text-3xl font-bold text-ink shadow-2xl`}
    >
      {p.icon}
      {p.label}
    </motion.button>
  );
}
