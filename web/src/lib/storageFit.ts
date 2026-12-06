const GIB = 1024 ** 3;

/**
 * Whether the browser's storage estimate says a file can't fit. The estimate is only advisory:
 * Brave reports a privacy-capped quota (exactly N GiB minus usage) while real OPFS writes go well past it
 * (verified with scripts/probe-opfs.mjs: a 2.2 GB write succeeds with "2 GiB left" reported).
 * So an estimate that is a whole number of GiB is not trusted to refuse a file; the write itself still
 * fails with a clear "out of storage" message if the disk really is full.
 */
export function definitelyTooBig(size: number, quota: number, usage: number): boolean {
  if (!quota) return false;
  const looksCapped = quota % GIB === 0;
  return !looksCapped && size > quota - usage;
}
