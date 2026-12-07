/** Where received files are kept. Which one a browser gets depends on what it can really do. */
export type StoreKind = 'opfs' | 'idb' | 'memory';

export interface Backend {
  readonly kind: StoreKind;
  /** Bytes already stored: where a resumed transfer carries on. */
  size(name: string): Promise<number>;
  /** Writes are sequential: `offset` is always the current size. */
  write(name: string, offset: number, bytes: Uint8Array): Promise<void>;
  /** Everything stored, read from disk where the browser can, not loaded into memory. */
  file(name: string): Promise<Blob>;
  remove(name: string): Promise<void>;
  names(): Promise<string[]>;
}

/**
 * The first store that works. Each opener tries itself out and throws if the browser only pretends to
 * support it (Safari's private windows are the usual case). The last one must not throw.
 */
export async function pickBackend(openers: (() => Promise<Backend>)[]): Promise<Backend> {
  let failure: unknown;
  for (const open of openers) {
    try {
      return await open();
    } catch (e) {
      failure = e;
    }
  }
  throw failure;
}
