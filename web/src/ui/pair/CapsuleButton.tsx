import { useState } from 'react';
import { Package } from 'lucide-react';
import { desktopPeople } from '../../platform/desktopContacts.ts';
import type { Contact } from '../../lib/contacts.ts';

/**
 * Desktop app only: "Capsule" makes one encrypted `.beam` file of chosen files that only this
 * contact's app opens, to carry over by hand when nothing else gets through.
 */
export function CapsuleButton({ person }: { person: Pick<Contact, 'key' | 'name'> }) {
  const [api] = useState(() => desktopPeople());
  const [note, setNote] = useState<string>();
  if (!api) return null;
  const make = () => {
    setNote(undefined);
    const name = `for ${person.name}`.replace(/[\\/:*?"<>|]/g, '').slice(0, 60);
    api.makeCapsule(person.key, name).then(
      (made) => made && setNote(`Capsule saved: ${made.files} file${made.files === 1 ? '' : 's'}. Only ${person.name} can open it.`),
      (e) => setNote(`No Capsule made: ${String(e)}`),
    );
  };
  return (
    <>
      <button
        className="btn btn-quiet"
        aria-label={`Make a Capsule for ${person.name}`}
        title={`One encrypted .beam file only ${person.name} can open. Carry it over on a USB stick or by mail.`}
        onClick={make}
      >
        <Package size={16} aria-hidden /> Capsule
      </button>
      {note && (
        <p role="status" className="basis-full text-sm text-muted">
          {note}
        </p>
      )}
    </>
  );
}
