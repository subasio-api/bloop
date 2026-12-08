import { useEffect, useState } from 'react';
import { ShieldCheck, Trash2 } from 'lucide-react';
import { listContacts, removeContact, type Contact } from '../../lib/contacts.ts';
import { colorFor } from '../../lib/people.ts';

/** The people saved on this device by pairing. */
export function SavedPeople() {
  const [people, setPeople] = useState<Contact[]>();
  const load = () => void listContacts().then(setPeople);
  useEffect(load, []);
  if (!people?.length) return null;
  return (
    <section className="surface flex flex-col gap-3 border border-edge p-5" aria-labelledby="saved-people">
      <h2 id="saved-people" className="text-sm font-extrabold uppercase tracking-widest text-muted">
        Your people
      </h2>
      <ul className="flex flex-col gap-2">
        {people.map((p) => (
          <li key={p.key} className="flex items-center gap-3">
            <span aria-hidden className="size-3 shrink-0 rounded-full" style={{ background: colorFor(p.key) }} />
            <span className="min-w-0 flex-1 truncate font-bold">{p.name}</span>
            {p.verified && (
              <span className="flex items-center gap-1 text-sm text-muted">
                <ShieldCheck size={16} aria-hidden /> Checked
              </span>
            )}
            <button
              className="btn btn-quiet !p-2"
              aria-label={`Remove ${p.name}`}
              onClick={() => void removeContact(p.key).then(load)}
            >
              <Trash2 size={16} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
