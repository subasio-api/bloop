/**
 * Removing trust must hold even if the page closes the moment it is chosen, but the contact database
 * (IndexedDB) writes later, and a closing page drops what it hasn't written. So it is first noted here,
 * synchronously (localStorage), then written to the contact, then the note is cleared. Every read of
 * contacts applies the notes still open, so a contact is never trusted again by a lost write.
 * Losing a "trust" is safe (the contact stays untrusted), so only removals are noted.
 */
const PREFIX = 'bloop-untrust:';

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem' | 'key' | 'length'>;

const local = (): Store | undefined => {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
};

export function untrustLog(storage: () => Store | undefined = local) {
  const safely = (f: (s: Store) => void) => {
    try {
      const s = storage();
      if (s) f(s);
    } catch {
      /* storage blocked: the database write is all there is */
    }
  };
  return {
    /** Trust in `key` was just removed: noted before anything else happens. Returns this note's mark. */
    note(key: string): string {
      const mark = crypto.randomUUID();
      safely((s) => s.setItem(PREFIX + key, mark));
      return mark;
    },
    /**
     * The removal is in the database now: clears the note, only if it is still the one marked `mark`
     * (a later removal's note stays until that one is written). Without `mark`: trust was given again.
     */
    clear: (key: string, mark?: string) =>
      safely((s) => {
        if (mark === undefined || s.getItem(PREFIX + key) === mark) s.removeItem(PREFIX + key);
      }),
    /** Contacts whose trust was removed but may not be written yet, each with its note's mark. */
    open(): Map<string, string> {
      const notes = new Map<string, string>();
      safely((s) => {
        for (let i = 0; i < s.length; i++) {
          const k = s.key(i);
          if (k?.startsWith(PREFIX)) notes.set(k.slice(PREFIX.length), s.getItem(k) ?? '');
        }
      });
      return notes;
    },
  };
}
