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
