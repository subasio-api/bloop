// The apps' file layer (`filelayer/`, Rust) in the browser, compiled to WebAssembly by
// `npm run filelayer`: the same code seals and opens the same frames on both. Loaded only when a
// transfer first needs it, so the first screen never pays for it.
import type * as Wasm from '../filelayer/pkg/bloop_file_layer_wasm.js';

export type FileLayer = Pick<
  typeof Wasm,
  'FileSealer' | 'FileOpener' | 'ManifestWriter' | 'ManifestReader' | 'chunkHash' | 'randomFileKey'
>;

/** Plain bytes in every chunk but a file's last. */
export const CHUNK_LEN = 1 << 20;
/** Ciphers a frame can name; `best` lets the file layer pick (XChaCha20-Poly1305 in a browser). */
export const Suite = { best: 0, aes256Gcm: 1, xchacha20Poly1305: 2 } as const;

let loading: Promise<FileLayer> | undefined;

/** Fetches and starts the WebAssembly once; a failed load is tried again on the next call. */
export function loadFileLayer(): Promise<FileLayer> {
  loading ??= import('../filelayer/pkg/bloop_file_layer_wasm.js')
    .then(async (wasm) => {
      await wasm.default();
      return wasm;
    })
    .catch((error: unknown) => {
      loading = undefined;
      throw error;
    });
  return loading;
}
