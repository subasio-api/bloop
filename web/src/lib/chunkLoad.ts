/**
 * Did loading a piece of the app's own code fail (a dropped connection, or an update that replaced the
 * file)? Each browser words it differently; anything else is a real bug and is not matched.
 */
export function isChunkLoadError(e: unknown): boolean {
  if (!(e instanceof Error)) return false;
  return /dynamically imported module|Importing a module script failed|error loading dynamically imported module/i.test(
    e.message,
  );
}
