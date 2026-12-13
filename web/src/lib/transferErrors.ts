/** Why a file transfer failed, in terms a person can act on. */
export type FailReason = 'storage' | 'damaged' | 'read' | 'other' | 'cancelled' | 'unsafe';

/** The error name of a chunk that failed its integrity check. */
export const DAMAGED = 'DamagedChunkError';

export function reasonFor(e: unknown): FailReason {
  const name = (e as { name?: string } | undefined)?.name ?? '';
  const msg = String((e as { message?: string } | undefined)?.message ?? e);
  if (name === DAMAGED) return 'damaged';
  if (name === 'QuotaExceededError' || /quota|no space|disk full|storage full/i.test(msg))
    return 'storage';
  if (name === 'NotFoundError' || name === 'NotReadableError' || name === 'SecurityError')
    return 'read';
  return 'other';
}

/** `side` is who is reading the message: the sender sees the other device's problem, the receiver its own. */
export function sayReason(r: FailReason, side: 'send' | 'receive' | 'save'): string {
  if (r === 'cancelled') return 'it was cancelled';
  if (r === 'read') return 'the file couldn’t be read, maybe it was moved or deleted';
  if (r === 'unsafe') return 'its folder path could reach outside the folder it is saved in, so it was refused';
  if (side === 'send') {
    if (r === 'storage') return 'the other device is out of storage space';
    if (r === 'damaged') return 'the file got damaged on the way';
    return 'the other device couldn’t save it';
  }
  if (r === 'storage') return 'this device is out of storage space';
  if (r === 'damaged') return 'the file got damaged on the way';
  return side === 'save' ? 'it couldn’t be saved to this device' : 'it couldn’t be stored on this device';
}

const VERB = { send: 'send', receive: 'receive', save: 'save' } as const;

/** "Couldn’t send report.pdf: the other device is out of storage space. Try again" */
export const failureText = (dir: 'send' | 'receive' | 'save', name: string, reason: string) =>
  `Couldn’t ${VERB[dir]} ${name}: ${reason.replace(/[.\s]+$/, '')}. Try again`;
