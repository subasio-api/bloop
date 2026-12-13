// Smaller copies (item 23): the pure sums. What size to make, what to call it, and whether it is worth sending.

/** How much to shrink: the longest side in pixels and how hard to compress. */
export interface Preset {
  id: 'medium' | 'small';
  label: string;
  maxSide: number;
  /** JPEG quality, 0 to 1. */
  quality: number;
  /** Video bits per second. */
  videoBps: number;
}

export const PRESETS: readonly Preset[] = [
  { id: 'medium', label: 'Medium (up to 1600 px)', maxSide: 1600, quality: 0.82, videoBps: 2_500_000 },
  { id: 'small', label: 'Small (up to 800 px)', maxSide: 800, quality: 0.7, videoBps: 800_000 },
];

/** The size that fits the longest side to `maxSide`, never larger than the original, never under 1 px. */
export function fitWithin(width: number, height: number, maxSide: number): { width: number; height: number } {
  const longest = Math.max(width, height);
  if (longest <= maxSide || longest <= 0) return { width, height };
  const k = maxSide / longest;
  return { width: Math.max(1, Math.round(width * k)), height: Math.max(1, Math.round(height * k)) };
}

/** `holiday.png` -> `holiday (smaller).jpg`. */
export function smallerName(name: string, ext: string): string {
  const dot = name.lastIndexOf('.');
  return `${dot > 0 ? name.slice(0, dot) : name} (smaller)${ext}`;
}

/** The copy is only offered when it is really smaller; otherwise the original is the better thing to send. */
export function worthSending(originalBytes: number, copyBytes: number): boolean {
  return copyBytes > 0 && copyBytes < originalBytes;
}

/** "62% smaller", or `undefined` when it is not smaller. */
export function savedText(originalBytes: number, copyBytes: number): string | undefined {
  if (!worthSending(originalBytes, copyBytes)) return undefined;
  return `${Math.round((1 - copyBytes / originalBytes) * 100)}% smaller`;
}
