import { useEffect, useState } from 'react';
import { ShieldCheck, Trash2 } from 'lucide-react';
import {
  dismissTrustSuggestion,
  listContacts,
  removeContact,
  setTrusted,
  type Contact,
} from '../../lib/contacts.ts';
import { colorFor } from '../../lib/people.ts';
import { isTrusted, shouldSuggestTrust } from '../../lib/trust.ts';

/** The people saved on this device by pairing. */
export function SavedPeople() {
  const [people, setPeople] = useState<Contact[]>();
  const load = () => void listContacts().then(setPeople);
  useEffect(load, []);
  if (!people?.length) return null;
  const then = (done: Promise<unknown>) => void done.then(load);
  return (
    <section className="surface flex flex-col gap-3 border border-edge p-5" aria-labelledby="saved-people">
      <h2 id="saved-people" className="text-sm font-extrabold uppercase tracking-widest text-muted">
        Your people
      </h2>
      <ul className="flex flex-col gap-3">
        {people.map((p) => (
          <li key={p.key} className="flex flex-col gap-2">
            <div className="flex items-center gap-3">
              <span aria-hidden className="size-3 shrink-0 rounded-full" style={{ background: colorFor(p.key) }} />
              <span className="min-w-0 flex-1 truncate font-bold">{p.name}</span>
              {p.verified && (
                <span className="flex items-center gap-1 text-sm text-muted">
                  <ShieldCheck size={16} aria-hidden /> Checked
                </span>
              )}
              <button
                className="btn btn-quiet"
                aria-pressed={isTrusted(p)}
                aria-label={`${isTrusted(p) ? 'Stop trusting' : 'Trust'} ${p.name}`}
                title={
                  isTrusted(p)
                    ? 'Trusted: they can see your internet address. Tap to go back to Private mode.'
                    : 'Not trusted: files go in Private mode, so they never see your internet address.'
                }
                onClick={() => then(setTrusted(p.key, !isTrusted(p)))}
              >
                {isTrusted(p) ? 'Trusted' : 'Trust'}
              </button>
              <button
                className="btn btn-quiet !p-2"
                aria-label={`Remove ${p.name}`}
                onClick={() => then(removeContact(p.key))}
              >
                <Trash2 size={16} />
              </button>
            </div>
            {shouldSuggestTrust(p) && (
              <p data-testid="trust-suggestion" className="flex flex-wrap items-center gap-2 text-sm text-muted">
                You often exchange files with {p.name}. Trust them for faster direct transfers? They would then
                see your internet address.
                <button className="btn btn-quiet" onClick={() => then(setTrusted(p.key, true))}>
                  Trust {p.name}
                </button>
                <button className="btn btn-quiet" onClick={() => then(dismissTrustSuggestion(p.key))}>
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
