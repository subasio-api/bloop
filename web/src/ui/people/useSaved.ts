import { useEffect, useState } from 'react';
import { listContacts, onContactsChange } from '../../lib/contacts.ts';

/** The identity keys saved in "my people", kept current as contacts are saved or removed. */
export function useSavedKeys(): Set<string> | undefined {
  const [keys, setKeys] = useState<Set<string>>();
  useEffect(() => {
    let live = true;
    const load = () =>
      void listContacts()
        .then((cs) => live && setKeys(new Set(cs.map((c) => c.key))))
        .catch(() => live && setKeys(new Set()));
    load();
    const off = onContactsChange(load);
    return () => {
      live = false;
      off();
    };
  }, []);
  return keys;
}
