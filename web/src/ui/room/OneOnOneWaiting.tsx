import { useEffect } from 'react';
import { UserRound } from 'lucide-react';
import { setKnock } from '../../transport/presenceStatus.ts';

/**
 * Alone in a 1-on-1: they come in by opening the 1-on-1 with you from My people. While this shows, your
 * presence record for them says you are waiting (a knock, item 27), so My people tells them on their device.
 */
export function OneOnOneWaiting({ contactKey, name }: { contactKey: string; name: string }) {
  useEffect(() => {
    setKnock(contactKey, Math.floor(Date.now() / 1000));
    return () => setKnock(contactKey, undefined);
  }, [contactKey]);
  return (
    <section
      data-testid="one-on-one-waiting"
      aria-label={`Waiting for ${name}`}
      className="surface mx-auto my-auto flex w-full max-w-2xl flex-col items-center gap-3 border border-edge p-6 text-center sm:p-10"
    >
      <UserRound size={32} aria-hidden className="text-violet" />
      <h1 className="font-display text-[28px] leading-tight">Waiting for {name}</h1>
      <p className="max-w-md text-muted">
        Only {name} can come in, and there is no code to share. They join when they open the 1-on-1 with you
        from My people. Files you send now wait on this device until they do.
      </p>
    </section>
  );
}
