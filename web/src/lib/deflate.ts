// Relay transfers of files that shrink (text, documents, raw data) go compressed: each chunk is
// deflated before it is sealed, so the relay carries fewer bytes. Chunks travel with one flag byte,
// [0][the bytes] or [1][deflate-raw of the bytes], so a chunk that wouldn't shrink goes as it is,
// and once the first chunk of a file didn't shrink the rest aren't tried. Only offered to a device
// that said it takes this (`z` in its hello); the offer says it with `z: 1`.

const STORED = 0;
const DEFLATED = 1;
/** A chunk is sent compressed only if it shrinks to this much or less. */
const WORTH = 0.95;
/** Nothing a chunk unpacks to may be bigger than the biggest chunk. */
export const MAX_UNPACKED = 256 * 1024;

/** Formats that are compressed already: not worth the time. Anything else is tried on its first chunk. */
const PACKED_TYPES = /^(image\/(jpeg|png|webp|gif|avif|heic|heif)|video\/|audio\/(?!wav|x-wav)|font\/woff2)|^application\/(zip|gzip|x-gzip|x-7z-compressed|vnd\.rar|x-rar-compressed|x-xz|zstd|x-bzip2|pdf|java-archive|vnd\.android\.package-archive|epub\+zip|vnd\.openxmlformats|x-apple-diskimage)/i;
const PACKED_NAMES = /\.(jpe?g|png|webp|gif|avif|heic|heif|mp4|m4v|mov|mkv|webm|avi|mp3|m4a|aac|ogg|opus|flac|zip|gz|tgz|7z|rar|xz|zst|bz2|pdf|docx|xlsx|pptx|odt|ods|epub|apk|jar|dmg|woff2)$/i;

/** Is a file of this type and name worth trying to compress? */
export function worthDeflating(mime: string, name: string): boolean {
  return !PACKED_TYPES.test(mime) && !PACKED_NAMES.test(name);
}

export async function deflate(bytes: Uint8Array): Promise<Uint8Array> {
  const out = new Blob([bytes as BlobPart]).stream().pipeThrough(new CompressionStream('deflate-raw'));
  return new Uint8Array(await new Response(out).arrayBuffer());
}

/** Unpacks at most `most` bytes; more than that, or bytes that aren't deflate, throw. */
export async function inflate(bytes: Uint8Array, most: number): Promise<Uint8Array> {
  const reader = new Blob([bytes as BlobPart])
    .stream()
    .pipeThrough(new DecompressionStream('deflate-raw'))
    .getReader();
  const out = new Uint8Array(most);
  let at = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return out.subarray(0, at);
    if (at + value.length > most) {
      await reader.cancel().catch(() => {});
      throw new Error('a chunk unpacks to more than it may');
    }
    out.set(value, at);
    at += value.length;
  }
}

/** Packs the chunks of one file, in order; `trying` goes off once a chunk didn't shrink. */
export function packer() {
  let trying = true;
  return async (chunk: Uint8Array): Promise<Uint8Array> => {
    if (trying && chunk.length) {
      const small = await deflate(chunk);
      if (small.length <= chunk.length * WORTH) return flagged(DEFLATED, small);
      trying = false;
    }
    return flagged(STORED, chunk);
  };
}

/** A packed chunk's bytes as they were in the file, at most `most` of them. */
export async function unpack(packed: Uint8Array, most: number): Promise<Uint8Array> {
  const body = packed.subarray(1);
  if (packed[0] === STORED && packed.length >= 1) {
    if (body.length > most) throw new Error('a chunk is bigger than what is left of the file');
    return body;
  }
  if (packed[0] === DEFLATED) return inflate(body, Math.min(most, MAX_UNPACKED));
  throw new Error('a chunk has no packing flag');
}

function flagged(flag: number, bytes: Uint8Array) {
  const out = new Uint8Array(1 + bytes.length);
  out[0] = flag;
  out.set(bytes, 1);
  return out;
}
