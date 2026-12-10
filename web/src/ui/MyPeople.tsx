import { ArrowLeft, UserPlus, Users } from 'lucide-react';
import { go } from './nav.ts';
import { ThemeToggle } from './bits.tsx';
import { SavedPeople } from './pair/SavedPeople.tsx';

/** My people: everyone saved on this device. Nothing here leaves the device. */
export function MyPeople() {
  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5 sm:p-6">
      <div className="flex items-center justify-between">
        <button onClick={() => go('/')} className="btn btn-quiet">
          <ArrowLeft size={18} /> Back
        </button>
        <ThemeToggle />
      </div>
      <div className="flex items-center gap-3">
        <Users size={28} aria-hidden className="text-violet" />
        <h1 className="font-display text-4xl sm:text-5xl">My people</h1>
      </div>
      <p className="text-muted">Saved only on this device. Your own linked devices are added by themselves.</p>
      <SavedPeople
        empty={
          <p data-testid="no-people" className="surface border border-edge p-5 text-muted">
            Nobody saved yet. In a room, open the menu on someone’s desk and choose Save to my people,
            or add someone by pairing.
          </p>
        }
      />
      <button onClick={() => go('/pair')} className="btn btn-quiet self-start">
        <UserPlus size={18} /> Add a person
      </button>
    </main>
  );
}
