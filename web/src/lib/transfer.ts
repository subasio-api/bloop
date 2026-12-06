/** File offer sent on the control channel before any bytes. */
export interface FileOffer {
  t: 'file';
  id: string;
  name: string;
  size: number;
  mime: string;
  hash: string;
}

/** Where incoming bytes go. In the app this is OPFS in a worker; in tests, memory. */
export interface Sink {
  size(name: string): Promise<number>;
  write(name: string, offset: number, bytes: Uint8Array): Promise<void>;
  hash(name: string): Promise<string>;
  remove(name: string): Promise<void>;
}

export const MAX_CHUNK = 64 * 1024;
const BLOCK = 1024 * 1024;

/** Chunk size the connection can carry: 64 KB, or less if the browser's SCTP limit is smaller. */
export const chunkSize = (maxMessageSize?: number | null) =>
  Math.min(MAX_CHUNK, maxMessageSize || 16 * 1024);

/** Reads 1 MB at a time from disk and yields chunks, starting at `from` (for resume). */
export async function* chunks(file: Blob, from: number, size: number): AsyncGenerator<Uint8Array> {
  for (let off = from; off < file.size; off += BLOCK) {
    const block = new Uint8Array(await file.slice(off, off + BLOCK).arrayBuffer());
    for (let i = 0; i < block.length; i += size) yield block.slice(i, i + size);
  }
}

/** Receiving side of one file. Bytes already in the sink are kept, which is what makes resume work. */
export class Incoming {
  received = 0;
  constructor(
    readonly offer: FileOffer,
    private sink: Sink,
    readonly store: string,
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
    if (this.received + chunk.length > this.offer.size) return this.fail();
    await this.sink.write(this.store, this.received, chunk);
    this.received += chunk.length;
    if (this.received < this.offer.size) return 'more';
    return (await this.sink.hash(this.store)) === this.offer.hash ? 'done' : this.fail();
  }

  private async fail() {
    await this.sink.remove(this.store);
    this.received = 0;
    return 'bad' as const;
  }
}
