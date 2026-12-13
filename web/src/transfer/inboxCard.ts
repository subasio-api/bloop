import { folderParts } from '../lib/relPath.ts';
import { displayName, type FileOffer } from '../lib/transfer.ts';
import { patch, type InboxItem } from '../store.ts';

type CardFile = NonNullable<InboxItem['file']>;

/** True if the offer names a folder that isn't a safe relative path: the file is refused whole. */
export const unsafePath = (m: FileOffer) => m.path !== undefined && !folderParts(m.path);

/** What an incoming file's card shows, from its offer: name, size, type, and its folder if it came in one. */
export function cardOf(m: FileOffer, rest: Pick<CardFile, 'store' | 'received' | 'status'> & Partial<CardFile>): CardFile {
  const inFolder = m.path !== undefined && !!folderParts(m.path);
  const batch = inFolder && typeof m.batch === 'string' && m.batch.length <= 64 ? m.batch : undefined;
  return {
    name: displayName(m.name),
    size: m.size,
    mime: m.mime,
    ...(inFolder ? { folder: m.path, batch } : {}),
    ...rest,
  };
}

/** Shows the card for file `id` from `from`: a new one on top, or the one there brought up to date. */
export function showCard(from: string, id: string, file: CardFile) {
  patch((s) =>
    s.inbox.some((i) => i.id === id)
      ? { inbox: s.inbox.map((i) => (i.id === id ? { ...i, file } : i)) }
      : { inbox: [{ id, from, at: Date.now(), file }, ...s.inbox] },
  );
}
