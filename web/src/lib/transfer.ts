/** File offer sent on the control channel before any bytes. */
export interface FileOffer {
  t: 'file';
  id: string;
  name: string;
  size: number;
  mime: string;
  hash: string;
  /** Fresh random salt (base64, 16 bytes) for this transfer attempt's own encryption key. Added when sending. */
  ks?: string;
  /**
   * App to app only: a one-time ticket the receiving app fetches the file with over iroh. The
   * receiver may ignore it and accept the old way instead (`transfer/iroh.ts`).
   */
  ticket?: string;
  /**
   * The folder the file sits in, inside a sent folder (`Photos/2024`). The receiver refuses a file
   * whose folder isn't a safe relative path (`lib/relPath.ts`).
   */
  path?: string;
  /** Files of one folder sent together share this, so the receiver shows and saves them as one. */
  batch?: string;
  /**
   * A Drop bundle: every file picked or dropped together (two or more) shares this id, and says how
   * many files the drop has (`count`). The receiver shows them as one card with Accept all, Decline
   * and Always accept, and later files of the drop follow that answer (`transfer/dropBundle.ts`).
   */
  bundleId?: string;
  count?: number;
  /**
   * An original behind a preview: the receiver asks first even when it would take files from this
   * device at once, so the original only comes when they say so.
   */
  hold?: true;
  /**
   * The chunks are packed (`lib/deflate.ts`): only offered to a device that said it takes them,
   * over the relay, for files that may shrink.
   */
  z?: 1;
}

/** Where incoming bytes go. In the app this is OPFS in a worker; in tests, memory. */
export interface Sink {
  size(name: string): Promise<number>;
  /**
   * Writes a piece at `offset`. A sink that opens pieces itself says how many bytes of the file the
   * piece held (0 for one it had already), never more than `most`.
   */
  write(name: string, offset: number, bytes: Uint8Array, most?: number): Promise<number | void>;
  hash(name: string): Promise<string>;
  remove(name: string): Promise<void>;
}

const MAX_CHUNK = 256 * 1024;

/** Chunk size the connection can carry: 256 KB, or less if the browser's SCTP limit is smaller. */
export const chunkSize = (maxMessageSize?: number | null) =>
  Math.min(MAX_CHUNK, maxMessageSize || 16 * 1024);

/**
 * Reads the file as one sequential stream (no repeated slice() calls on a possibly stale File)
 * and yields chunks of `size`, starting at `from` (for resume).
 */
export async function* chunks(file: Blob, from: number, size: number): AsyncGenerator<Uint8Array> {
  if (from >= file.size) return;
  const reader = (from ? file.slice(from) : file).stream().getReader();
  let rest = new Uint8Array(0);
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (value?.length) {
        if (rest.length) {
          const joined = new Uint8Array(rest.length + value.length);
          joined.set(rest);
          joined.set(value, rest.length);
          rest = joined;
        } else rest = value;
        let i = 0;
        for (; i + size <= rest.length; i += size) yield rest.slice(i, i + size);
        rest = rest.slice(i);
      }
      if (done) break;
    }
    if (rest.length) yield rest;
  } finally {
    await reader.cancel().catch(() => {});
  }
}

/** Reads a whole file in order on the calling thread, so the File never crosses into a worker. */
export async function* blocks(file: Blob): AsyncGenerator<Uint8Array> {
  const reader = file.stream().getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (value?.length) yield value;
      if (done) return;
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

/**
 * Characters that change how the text around them is shown (direction marks and overrides): an
 * override can make `exe.txt` read as `txt.exe`. As `net/src/safe_name.rs` removes them.
 */
const HIDES_ORDER = /[‎‏؜‪-‮⁦-⁩]/g;

/** A name safe to save under on any OS: no path parts, no reserved characters, no trailing dots/spaces. */
export function safeFileName(name: string): string {
  let n = name.normalize('NFC').replace(HIDES_ORDER, '');
  // eslint-disable-next-line no-control-regex
  n = n.replace(/[\u0000-\u001f\u007f<>:"/\\|?*]/g, '_');
  n = n.replace(/^[.\s]+|[.\s]+$/g, '');
  if (/^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$/i.test(n)) n = `_${n}`;
  if (n.length > 180) {
    const dot = n.lastIndexOf('.');
    const ext = dot > 0 && n.length - dot <= 12 ? n.slice(dot) : '';
    n = n.slice(0, 180 - ext.length) + ext;
  }
  return n || 'file';
}

/**
 * The name to show: undoes URL-style %XX escaping that some apps leave in a filename, and drops
 * characters that would show it in another order.
 */
export function displayName(name: string): string {
  let shown = name;
  if (/%[0-9a-f]{2}/i.test(name)) {
    try {
      shown = decodeURIComponent(name);
    } catch {
      // Not real escaping: shown as it came.
    }
  }
  return shown.replace(HIDES_ORDER, '');
}

/** Receiving side of one file. Bytes already in the sink are kept, which is what makes resume work. */
export class Incoming {
  received = 0;
  constructor(
    readonly offer: FileOffer,
    private sink: Sink,
    readonly store: string,
    /** Bytes a pushed piece carries on top of the file's own (when the sink is the one that decrypts). */
    private overhead = 0,
  ) {}

  /** Returns the offset to ask the sender to start from. */
  async start(): Promise<number> {
    this.received = await this.sink.size(this.store);
    if (this.received > this.offer.size) {
      await this.sink.remove(this.store);
      this.received = 0;
    }
    return this.received;
  }

  async push(chunk: Uint8Array): Promise<'more' | 'done' | 'bad'> {
    // An empty file has no pieces at all, only the empty one that finishes it.
    const length = chunk.length ? chunk.length - this.overhead : 0;
    const most = this.offer.size - this.received;
    // A packed piece may hold more than it measures: the sink checks it against `most`.
    if (length < 0 || (!this.offer.z && length > most)) return this.fail();
    const wrote = await this.sink.write(this.store, this.received, chunk, most);
    const n = typeof wrote === 'number' ? wrote : length;
    if (n > most) return this.fail();
    this.received += n;
    if (this.received < this.offer.size) return 'more';
    return (await this.sink.hash(this.store)) === this.offer.hash ? 'done' : this.fail();
  }

  private async fail() {
    await this.sink.remove(this.store);
    this.received = 0;
    return 'bad' as const;
  }
}
