import { folderParts, topFolder } from '../lib/relPath.ts';
import { displayName, type FileOffer } from '../lib/transfer.ts';
import { patch, type InboxItem } from '../store.ts';
import { bundleOf } from './dropBundle.ts';

type CardFile = NonNullable<InboxItem['file']>;

/** True if the offer names a folder that isn't a safe relative path: the file is refused whole. */
export const unsafePath = (m: FileOffer) => m.path !== undefined && !folderParts(m.path);

const inFolder = (m: FileOffer) => m.path !== undefined && !!folderParts(m.path);

/** The batch of a file sent in a folder, if the offer's is a short string. */
const batchOf = (m: FileOffer) =>
  inFolder(m) && typeof m.batch === 'string' && m.batch.length <= 64 ? m.batch : undefined;

/** What an incoming file's card shows, from its offer: name, size, type, and its folder if it came in one. */
export function cardOf(m: FileOffer, rest: Pick<CardFile, 'store' | 'received' | 'status'> & Partial<CardFile>): CardFile {
  return {
    name: displayName(m.name),
    size: m.size,
    mime: m.mime,
    ...(inFolder(m) ? { folder: m.path, batch: batchOf(m) } : {}),
    ...(bundleOf(m) ? { bundle: bundleOf(m) } : {}),
    ...rest,
  };
}

/**
 * The person's Accept or Decline for a whole folder (one top folder of one send, from one device):
 * its files are offered a few at a time, and the later ones follow the same answer.
 */
export class FolderAnswers {
  private answers = new Map<string, boolean>();

  private static key = (from: string, batch: string, folder: string) => `${from}\n${batch}\n${topFolder(folder)}`;

  set(from: string, batch: string, folder: string, accept: boolean) {
    this.answers.set(FolderAnswers.key(from, batch, folder), accept);
  }

  /** True (accepted), false (declined), or undefined (not answered, or not in a folder). */
  get(from: string, m: FileOffer): boolean | undefined {
    const batch = batchOf(m);
    return batch ? this.answers.get(FolderAnswers.key(from, batch, m.path!)) : undefined;
  }
}

/** Shows the card for file `id` from `from`: a new one on top, or the one there brought up to date. */
export function showCard(from: string, id: string, file: CardFile) {
  patch((s) =>
    s.inbox.some((i) => i.id === id)
      ? { inbox: s.inbox.map((i) => (i.id === id ? { ...i, file } : i)) }
      : { inbox: [{ id, from, at: Date.now(), file }, ...s.inbox] },
  );
}
