/* tslint:disable */
/* eslint-disable */

/**
 * Opens one file of a transfer, frame by frame, in order. A refused frame changes nothing.
 */
export class FileOpener {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * The file's summary once its end frame has opened (`Truncated` before that).
     */
    finish(): FileSummary;
    /**
     * Opens file number `file` under `key`, after the full chunks whose hashes `earlier` holds.
     */
    constructor(key: Uint8Array | number[], file: bigint, earlier: Uint8Array | number[]);
    /**
     * The index of the chunk expected next.
     */
    nextIndex(): bigint;
    /**
     * Opens the next frame: a chunk's plain bytes, or `undefined` for the end frame (the file
     * is then complete and matches; `finish` gives its summary).
     */
    open(frame: Uint8Array | number[]): Uint8Array | undefined;
}

/**
 * Seals one file of a transfer, chunk by chunk (1 MiB each, the last may be shorter).
 */
export class FileSealer {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Seals the end frame; nothing can be sealed after it.
     */
    finish(): Uint8Array;
    /**
     * Seals file number `file` under the 32-byte `key` with `suite` (see above), from chunk
     * `earlier.length / 32` on, after the full chunks whose hashes `earlier` holds.
     */
    constructor(key: Uint8Array | number[], file: bigint, suite_byte: number, earlier: Uint8Array | number[]);
    /**
     * The index of the chunk sealed next.
     */
    nextIndex(): bigint;
    /**
     * Seals the next chunk.
     */
    sealChunk(plain: Uint8Array | number[]): Uint8Array;
}

/**
 * What a finished file was: its chunk count, length and digest.
 */
export class FileSummary {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Number of chunks.
     */
    readonly chunks: bigint;
    /**
     * BLAKE3 over every chunk's hash, in order.
     */
    readonly digest: Uint8Array;
    /**
     * Length in bytes.
     */
    readonly len: bigint;
}

/**
 * One entry of a received manifest.
 */
export class ManifestEntry {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * True for a folder.
     */
    readonly isFolder: boolean;
    /**
     * Its number: for a file, the stream its bytes come in.
     */
    readonly number: bigint;
    /**
     * Folder names, then its own name (checked: no empty, `.`, `..` or separator).
     */
    readonly path: string[];
    /**
     * A file's length in bytes (0 for a folder).
     */
    readonly size: bigint;
}

/**
 * Reads a manifest from its frames, in order; take the entries with `nextEntry`.
 */
export class ManifestReader {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * The number of entries, once the whole manifest has opened (`Truncated` before that).
     */
    finish(): bigint;
    /**
     * True once the end frame has opened after a complete listing.
     */
    isComplete(): boolean;
    /**
     * Reads a manifest sealed under the 32-byte transfer `key`.
     */
    constructor(key: Uint8Array | number[]);
    /**
     * The next entry read, or `undefined` if none is waiting.
     */
    nextEntry(): ManifestEntry | undefined;
    /**
     * Opens the next frame. A frame that doesn't open changes nothing; an entry the format
     * doesn't allow ends the manifest (`BadManifest` from then on).
     */
    open(frame: Uint8Array | number[]): void;
}

/**
 * Writes a manifest entry by entry; take the sealed frames with `nextFrame`.
 */
export class ManifestWriter {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Adds a file of `size` bytes at `path` (folder names, then its own name). Its number is
     * the count of entries added before it.
     */
    addFile(path: string[], size: bigint): void;
    /**
     * Adds a folder at `path` (so empty folders arrive too).
     */
    addFolder(path: string[]): void;
    /**
     * Ends the list; the last frames, the end frame last, are then ready.
     */
    finish(): void;
    /**
     * A manifest under the 32-byte transfer `key`, sealed with `suite` (0: this device's best).
     */
    constructor(key: Uint8Array | number[], suite_byte: number);
    /**
     * The next sealed frame to send, or `undefined` if none is ready.
     */
    nextFrame(): Uint8Array | undefined;
}

/**
 * BLAKE3 hash of a chunk's plain bytes: what a resumed sealer or opener takes for kept chunks.
 */
export function chunkHash(plain: Uint8Array | number[]): Uint8Array;

/**
 * A new random 32-byte transfer key.
 */
export function randomFileKey(): Uint8Array;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_fileopener_free: (a: number, b: number) => void;
    readonly __wbg_filesealer_free: (a: number, b: number) => void;
    readonly __wbg_filesummary_free: (a: number, b: number) => void;
    readonly __wbg_manifestentry_free: (a: number, b: number) => void;
    readonly __wbg_manifestreader_free: (a: number, b: number) => void;
    readonly __wbg_manifestwriter_free: (a: number, b: number) => void;
    readonly chunkHash: (a: number, b: number) => [number, number];
    readonly fileopener_finish: (a: number) => [number, number, number];
    readonly fileopener_new: (a: number, b: number, c: bigint, d: number, e: number) => [number, number, number];
    readonly fileopener_nextIndex: (a: number) => bigint;
    readonly fileopener_open: (a: number, b: number, c: number) => [number, number, number, number];
    readonly filesealer_finish: (a: number) => [number, number, number, number];
    readonly filesealer_new: (a: number, b: number, c: bigint, d: number, e: number, f: number) => [number, number, number];
    readonly filesealer_nextIndex: (a: number) => bigint;
    readonly filesealer_sealChunk: (a: number, b: number, c: number) => [number, number, number, number];
    readonly filesummary_chunks: (a: number) => bigint;
    readonly filesummary_digest: (a: number) => [number, number];
    readonly filesummary_len: (a: number) => bigint;
    readonly manifestentry_isFolder: (a: number) => number;
    readonly manifestentry_number: (a: number) => bigint;
    readonly manifestentry_path: (a: number) => [number, number];
    readonly manifestentry_size: (a: number) => bigint;
    readonly manifestreader_finish: (a: number) => [bigint, number, number];
    readonly manifestreader_isComplete: (a: number) => number;
    readonly manifestreader_new: (a: number, b: number) => [number, number, number];
    readonly manifestreader_nextEntry: (a: number) => number;
    readonly manifestreader_open: (a: number, b: number, c: number) => [number, number];
    readonly manifestwriter_addFile: (a: number, b: number, c: number, d: bigint) => [number, number];
    readonly manifestwriter_addFolder: (a: number, b: number, c: number) => [number, number];
    readonly manifestwriter_finish: (a: number) => [number, number];
    readonly manifestwriter_new: (a: number, b: number, c: number) => [number, number, number];
    readonly manifestwriter_nextFrame: (a: number) => [number, number];
    readonly randomFileKey: () => [number, number, number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
