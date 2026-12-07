export type SaveMethod = 'native' | 'picker' | 'share' | 'download';

/** Which ways to save, in order, given what this browser offers. Brave, Firefox and Safari fall through to share/download. */
export function chooseSaveMethod(env: {
  tauri: boolean;
  picker: boolean;
  ios: boolean;
  canShare: boolean;
}): SaveMethod[] {
  const order: SaveMethod[] = [];
  if (env.tauri) order.push('native');
  if (env.picker) order.push('picker');
  if (env.ios && env.canShare) order.push('share');
  order.push('download');
  return order;
}

/**
 * Tries each way in turn: a share sheet or folder picker that refuses falls through to the next one.
 * Closing the sheet or picker (AbortError) is the person's choice, so nothing else happens.
 */
export async function trySave(
  order: SaveMethod[],
  ways: Record<SaveMethod, () => Promise<unknown>>,
): Promise<SaveMethod | 'cancelled'> {
  let failure: unknown;
  for (const method of order) {
    try {
      await ways[method]();
      return method;
    } catch (e) {
      if ((e as Error)?.name === 'AbortError') return 'cancelled';
      failure = e;
    }
  }
  throw failure;
}
