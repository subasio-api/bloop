/** Can this browser pack and unpack deflate-raw (Compression Streams; Safari 16.4+, Firefox 113+)? */
export function canDeflate(): boolean {
  try {
    new CompressionStream('deflate-raw');
    new DecompressionStream('deflate-raw');
    return true;
  } catch {
    return false;
  }
}
