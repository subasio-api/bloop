import { useEffect } from 'react';
import { Lock, LogIn, Plus, Radio, UserPlus, Users, WifiOff } from 'lucide-react';
import { newCode } from '@bloop/shared';
import { go, roomPath } from './nav.ts';
import { ThemeToggle, Wordmark } from './bits.tsx';
import { SettingsButton } from './SettingsButton.tsx';
import { InstallButton } from './InstallButton.tsx';
import { nearbyLink } from '../platform/nearby.ts';
import { preloadRoom } from './preload.ts';
import { RoomList, useSavedRooms } from './RoomList.tsx';
import { codeOf } from '../lib/roomRules.ts';

export function Home() {
  const rooms = useSavedRooms();
  // Both buttons lead to a key exchange: fetch the next screens and the wasm while the user decides.
  useEffect(() => {
    void import('./Join.tsx');
    preloadRoom();
  }, []);
  return (
    <main className="relative mx-auto flex min-h-full max-w-3xl flex-col items-center justify-center gap-8 p-5 sm:p-8">
      <div className="fixed right-4 top-4 flex gap-2">
        <ThemeToggle />
        <SettingsButton />
      </div>
      <div className="rise-in text-center">
        <h1>
          <Wordmark className="text-6xl" />
        </h1>
        <p className="mt-3 text-base text-muted">Send files and messages between your devices.</p>
      </div>
      <div className="grid w-full gap-4 sm:grid-cols-2">
        <BigButton
          primary
          icon={<Plus size={32} />}
          label="Create Room"
          hint="Get a code to share"
          onClick={() => go(roomPath(newCode()), { create: true })}
        />
        <BigButton
          icon={<LogIn size={32} />}
          label="Join Room"
          hint="Type or scan a code"
          onClick={() => go('/join')}
        />
      </div>
      <div className="flex flex-wrap justify-center gap-3">
        <button onClick={() => go('/people')} className="btn btn-quiet">
          <Users size={18} /> My people
        </button>
        <button onClick={() => go('/pair')} className="btn btn-quiet">
          <UserPlus size={18} /> Add a person
        </button>
        <button onClick={() => go('/offline')} className="btn btn-quiet">
          <WifiOff size={18} /> Pair offline
        </button>
        {nearbyLink() && (
          <button onClick={() => go('/nearby')} className="btn btn-quiet">
            <Radio size={18} /> Nearby
          </button>
        )}
      </div>
      {rooms && rooms.length > 0 && (
        <section className="w-full" aria-labelledby="your-rooms">
          <h2 id="your-rooms" className="mb-2 text-sm font-bold text-muted">
            Your rooms
          </h2>
          <RoomList list={rooms} open={(r) => go(roomPath(codeOf(r)))} />
        </section>
      )}
      <InstallButton className="items-center" />
      <p className="flex items-center gap-2 text-center text-sm text-muted">
        <Lock size={14} aria-hidden /> Files and messages go straight between devices, end-to-end
        encrypted.
      </p>
    </main>
  );
}

function BigButton(p: {
  icon: React.ReactNode;
  label: string;
  hint: string;
  primary?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={p.onClick}
      className={`btn flex-col !gap-2 !py-8 text-xl ${p.primary ? 'tone-violet' : 'btn-quiet'}`}
    >
      {p.icon}
      <span className="font-bold">{p.label}</span>
      <span className="text-sm font-normal opacity-90">{p.hint}</span>
    </button>
  );
}
