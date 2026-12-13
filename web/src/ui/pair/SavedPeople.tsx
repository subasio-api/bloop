import { useEffect, useReducer, useState } from 'react';
import { isKnocking, isOpenNow, onPresenceChange } from '../../transport/presenceStatus.ts';
import { Check, MessagesSquare, ShieldCheck, Trash2 } from 'lucide-react';
import { openOneOnOne } from '../nav.ts';
import {
  dismissTrustSuggestion,
  listContacts,
  onContactsChange,
  removeContact,
  setAlwaysAccept,
  setTrusted,
  sourceOf,
  type Contact,
  type ContactSource,
} from '../../lib/contacts.ts';
import { colorFor } from '../../lib/people.ts';
import { peopleBook } from '../../lib/peopleBook.ts';
import { isTrusted, shouldSuggestTrust } from '../../lib/trust.ts';
import { CapsuleButton } from './CapsuleButton.tsx';

const SOURCE: Record<ContactSource, string> = {
  paired: 'Paired',
  room: 'Met in a room',
  linked: 'Your device',
};

/** The people saved on this device: paired, saved from a room, or your own linked devices. */
export function SavedPeople({ empty }: { empty?: React.ReactNode }) {
  const [people, setPeople] = useState<Contact[]>();
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  useEffect(() => onPresenceChange(redraw), []);
  useEffect(() => {
    const load = () => void listContacts().then(setPeople);
    load();
    return onContactsChange(load);
  }, []);
  if (!people) return null;
  if (!people.length) return empty ?? null;
  // The list reloads itself through onContactsChange once each change is written.
  const act = (done: Promise<unknown>) => void done;
  return (
    <section className="surface flex flex-col gap-3 border border-edge p-5" aria-labelledby="saved-people">
      <h2 id="saved-people" className="text-sm font-extrabold uppercase tracking-widest text-muted">
        Your people
      </h2>
      <ul className="flex flex-col gap-3">
        {peopleBook(people).map(({ contact: p, tier }) => (
          <li key={p.key} className="flex flex-col gap-2" data-testid="person-row" data-tier={tier}>
            <div className="flex flex-wrap items-center gap-3">
              <span
                aria-hidden
                className="size-3 shrink-0 rounded-full"
                style={{ background: p.color ?? colorFor(p.key) }}
              />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-bold">{p.name}</span>
                <span className="text-xs text-muted">{SOURCE[sourceOf(p)]}</span>
              </span>
              <span
                data-testid="presence"
                data-open={isOpenNow(p.key)}
                className={`flex items-center gap-1 text-sm ${isOpenNow(p.key) ? 'font-bold text-violet' : 'text-muted'}`}
              >
                <span
                  aria-hidden
                  className={`size-2 rounded-full ${isOpenNow(p.key) ? 'bg-violet' : 'bg-edge'}`}
                />
                {isOpenNow(p.key) ? 'Open now' : 'Offline'}
              </span>
              {isKnocking(p.key) && (
                <span
                  data-testid="knocking"
                  className="rounded-full bg-violet/15 px-2 py-0.5 text-sm font-bold text-violet"
                  title={`${p.name} is waiting for you in your 1-on-1, or has files waiting for you. Open the 1-on-1 to get them.`}
                >
                  Incoming
                </span>
              )}
              <span
                data-testid="tier"
                className="text-sm text-muted"
                title={
                  tier === 'direct'
                    ? 'Direct allowed: the fastest path, which can show them your internet address.'
                    : 'Shielded: only over Tor, so they never see your internet address.'
                }
              >
                {tier === 'direct' ? 'Direct' : 'Shielded'}
              </span>
              {p.verified && (
                <span className="flex items-center gap-1 text-sm text-muted">
                  <ShieldCheck size={16} aria-hidden /> Checked
                </span>
              )}
              <button
                className={`btn ${isKnocking(p.key) ? 'tone-violet' : 'btn-quiet'}`}
                aria-label={`1-on-1 with ${p.name}`}
                title={`Open a private room with ${p.name}. No code needed; only the two of you can be in it.`}
                onClick={() => openOneOnOne(p.key)}
              >
                <MessagesSquare size={16} aria-hidden /> 1-on-1
              </button>
              <button
                className="btn btn-quiet"
                aria-pressed={isTrusted(p)}
                aria-label={`${isTrusted(p) ? 'Stop trusting' : 'Trust'} ${p.name}`}
                title={
                  isTrusted(p)
                    ? 'Trusted: they can see your internet address. Tap to go back to Private mode.'
                    : 'Not trusted: files go in Private mode, so they never see your internet address.'
                }
                onClick={() => act(setTrusted(p.key, !isTrusted(p)))}
              >
                {isTrusted(p) ? 'Trusted' : 'Trust'}
              </button>
              {sourceOf(p) !== 'linked' && (
                <button
                  className="btn btn-quiet"
                  aria-pressed={p.alwaysAccept === true}
                  aria-label={`Always accept files from ${p.name}`}
                  title={
                    p.alwaysAccept
                      ? 'Their files arrive without asking. Tap to be asked first again.'
                      : 'You are asked before their files arrive. Tap to accept them automatically.'
                  }
                  onClick={() => act(setAlwaysAccept(p.key, !p.alwaysAccept))}
                >
                  {p.alwaysAccept && <Check size={16} aria-hidden />} Always accept
                </button>
              )}
              <CapsuleButton person={p} />
              <button
                className="btn btn-quiet !p-2"
                aria-label={`Remove ${p.name}`}
                onClick={() => act(removeContact(p.key))}
              >
                <Trash2 size={16} />
              </button>
            </div>
            {shouldSuggestTrust(p) && (
              <p data-testid="trust-suggestion" className="flex flex-wrap items-center gap-2 text-sm text-muted">
                You often exchange files with {p.name}. Trust them for faster direct transfers? They would then
                see your internet address.
                <button className="btn btn-quiet" onClick={() => act(setTrusted(p.key, true))}>
                  Trust {p.name}
                </button>
                <button className="btn btn-quiet" onClick={() => act(dismissTrustSuggestion(p.key))}>
                  Not now
                </button>
              </p>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
