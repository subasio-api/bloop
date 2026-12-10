import { useEffect, useMemo, useState } from 'react';
import { ArrowLeft } from 'lucide-react';
import { getContact, type Contact } from '../lib/contacts.ts';
import { identity, type Identity } from '../lib/identity.ts';
import { oneOnOneCode } from '../lib/oneOnOne.ts';
import { go } from './nav.ts';
import { Room } from './Room.tsx';

/** A 1-on-1 with a saved person: their private room, no code to share, and only the two of you get in. */
export function OneOnOne({ contactKey }: { contactKey?: string }) {
  const [found, setFound] = useState<{ me: Identity; them?: Contact }>();
  useEffect(() => {
    let live = true;
    void Promise.all([identity(), contactKey ? getContact(contactKey) : undefined]).then(
      ([me, them]) => live && setFound({ me, them }),
    );
    return () => void (live = false);
  }, [contactKey]);
  const code = useMemo(
    () => found?.them && !found.me.throwaway && oneOnOneCode(found.them.pairSecret, found.me.key, found.them.key),
    [found],
  );
  if (!found) return null;
  if (!found.them || !code)
    return (
      <main className="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-5 p-5">
        <p data-testid="one-on-one-missing" className="surface border border-edge p-5 text-muted">
          {found.them
            ? 'bloop is open in another tab. Use that tab for a 1-on-1.'
            : 'That person is not saved on this device.'}
        </p>
        <button onClick={() => go('/people')} className="btn btn-quiet self-start">
          <ArrowLeft size={18} /> My people
        </button>
      </main>
    );
  // One side makes the room and the other joins it, by their keys, so both never make it at once. The joiner
  // waits as long as it takes, and the maker lets only the other side in.
  return (
    <Room
      key={code.password}
      code={code}
      create={found.me.key < found.them.key}
      oneOnOne={{ key: found.them.key, name: found.them.name }}
    />
  );
}
