import { folderOf, inFolder, isNative, type Outgoing } from './outgoing.ts';

/**
 * Files waiting to go to someone who isn't here, kept on this device so they survive a reload.
 * In the browser the bytes are copied into the app's own storage (a `File` can't be kept across a
 * reload); in the desktop app only the picked path is kept. Storage is injected: no browser here.
 */

/** Copies of waiting files are kept under names starting with this, so "Clear history" leaves them alone. */
export const COPY_PREFIX = 'out-';

/** Where a waiting file's bytes are: a copy the app holds, or the picked path the app reads. */
export type Kept = { copy: string } | { path: string };

/** One waiting file. `to` is the recipient contact's identity key. */
export interface Parcel {
  id: string;
  to: string;
  name: string;
  size: number;
  type: string;
  added: number;
  kept: Kept;
  /** The folders it sat in inside a sent folder (`Trip/day 1`), so it arrives in them. */
  folder?: string;
}

/** Where the list of parcels is saved. */
export interface ParcelDb {
  all(): Promise<Parcel[]>;
  put(p: Parcel): Promise<void>;
  del(id: string): Promise<void>;
}

/** Where copies of files are held. */
export interface ParcelFiles {
  /** Copies the file in; returns the name it is kept under. */
  keep(file: File): Promise<string>;
  /** The copy as a file, or nothing if the browser has dropped it. */
  open(copy: string, name: string, type: string): Promise<File | undefined>;
  drop(copy: string): Promise<void>;
}

export class Outbox {
  private parcels: Parcel[] = [];
  private listeners = new Set<() => void>();

  constructor(
    private db: ParcelDb,
    private files: ParcelFiles,
    private newId: () => string = () => crypto.randomUUID(),
    private now: () => number = Date.now,
  ) {}

  /** Reads what the last visit left waiting. Call once, before anything else. */
  async load() {
    this.parcels = (await this.db.all()).sort((a, b) => a.added - b.added);
    this.changed();
  }

  /** Called after the waiting list changes. Returns the unsubscribe. */
  onChange(f: () => void): () => void {
    this.listeners.add(f);
    return () => void this.listeners.delete(f);
  }

  /** What is waiting for this person, oldest first. */
  for(to: string): Parcel[] {
    return this.parcels.filter((p) => p.to === to);
  }

  /** Everyone with something waiting. */
  people(): string[] {
    return [...new Set(this.parcels.map((p) => p.to))];
  }

  /** Queues a file for a person: copies it in the browser, remembers the path in the app. */
  async queue(to: string, file: Outgoing): Promise<Parcel> {
    const kept: Kept = isNative(file) ? { path: file.path } : { copy: await this.files.keep(file) };
    const p: Parcel = {
      id: this.newId(),
      to,
      name: file.name,
      size: file.size,
      type: file.type,
      added: this.now(),
      kept,
      ...(folderOf(file) ? { folder: folderOf(file) } : {}),
    };
    try {
      await this.db.put(p);
    } catch (e) {
      if ('copy' in kept) await this.files.drop(kept.copy).catch(() => {});
      throw e;
    }
    this.parcels.push(p);
    this.changed();
    return p;
  }

  /**
   * The file to send for a parcel. A parcel whose copy has gone missing is dropped and nothing is
   * returned, so it can't block the ones behind it. A path is checked only when it is read.
   */
  async file(p: Parcel): Promise<Outgoing | undefined> {
    const back = (f: Outgoing) => (p.folder ? inFolder(f, `${p.folder}/${p.name}`) : f);
    if ('path' in p.kept) return back({ path: p.kept.path, name: p.name, size: p.size, type: '' });
    const f = await this.files.open(p.kept.copy, p.name, p.type).catch(() => undefined);
    if (!f) await this.remove(p.id);
    return f && back(f);
  }

  /** Sent, refused or cancelled: it leaves the list and its copy is deleted. */
  async remove(id: string) {
    const p = this.parcels.find((x) => x.id === id);
    if (!p) return;
    this.parcels = this.parcels.filter((x) => x !== p);
    this.changed();
    await this.db.del(id);
    if ('copy' in p.kept) await this.files.drop(p.kept.copy).catch(() => {});
  }

  /** Cancels everything waiting for one person. */
  async cancelFor(to: string) {
    for (const p of this.for(to)) await this.remove(p.id);
  }

  private changed() {
    this.listeners.forEach((f) => f());
  }
}
