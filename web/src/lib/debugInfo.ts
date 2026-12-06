/** Where in a transfer something went wrong. Shown under Details and in the debug text. */
export type Step = 'pick' | 'hash' | 'read' | 'worker' | 'encrypt' | 'write' | 'save';

/** The raw facts about one failure. Never holds file contents, keys or secrets. */
export interface FailDetail {
  step: Step;
  errorName: string;
  errorMessage: string;
  size?: number;
  type?: string;
}

export function detailOf(
  e: unknown,
  step: Step,
  file?: { size: number; type: string },
): FailDetail {
  const err = e as { name?: string; message?: string } | undefined;
  return {
    step,
    errorName: String(err?.name ?? typeof e),
    errorMessage: String(err?.message ?? e),
    size: file?.size,
    type: file?.type || undefined,
  };
}

function readEnv() {
  const nav = typeof navigator === 'undefined' ? undefined : navigator;
  return { ua: nav?.userAgent ?? 'unknown', platform: nav?.platform ?? 'unknown' };
}

/** Plain text a person can paste into a bug report. */
export function debugText(d: FailDetail, env = readEnv()): string {
  return [
    'bloop debug info',
    `browser: ${env.ua}`,
    `os: ${env.platform}`,
    `step: ${d.step}`,
    `error: ${d.errorName}: ${d.errorMessage}`,
    `size: ${d.size ?? 'unknown'}`,
    `type: ${d.type ?? 'unknown'}`,
  ].join('\n');
}

/** Same details, to the console, so they are there even if the card is dismissed. */
export function logFailure(name: string, d: FailDetail) {
  console.error(`bloop: transfer failed at "${d.step}" (${d.errorName}: ${d.errorMessage})`, {
    file: name,
    size: d.size,
    type: d.type,
  });
}
