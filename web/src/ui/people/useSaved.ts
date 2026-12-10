import { useEffect, useMemo, useState } from 'react';
import { listContacts, onContactsChange, type Contact } from '../../lib/contacts.ts';

/** My people, kept current as contacts are saved or removed. Undefined until first read. */
export function useSavedPeople(): Contact[] | undefined {
  const [people, setPeople] = useState<Contact[]>();
  useEffect(() => {
    let live = true;
    const load = () =>
      void listContacts()
        .then((cs) => live && setPeople(cs))
        .catch(() => live && setPeople([]));
    load();
    const off = onContactsChange(load);
    return () => {
      live = false;
      off();
    };
  }, []);
  return people;
}

/** The identity keys saved in "my people", kept current as contacts are saved or removed. */
export function useSavedKeys(): Set<string> | undefined {
  const people = useSavedPeople();
  return useMemo(() => people && new Set(people.map((c) => c.key)), [people]);
}
