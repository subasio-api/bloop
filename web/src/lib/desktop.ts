/** Helpers for running inside the Tauri desktop shell. Every export is a no-op or `false` in a browser. */

export const isTauri = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Native "Save as" dialog, then stream the file to the chosen path. Returns false if the user cancelled. */
export async function saveFileNative(file: File): Promise<boolean> {
  const { save } = await import('@tauri-apps/plugin-dialog');
  const path = await save({ defaultPath: file.name });
  if (!path) return false;
  const { open } = await import('@tauri-apps/plugin-fs');
  const out = await open(path, { write: true, create: true, truncate: true });
  try {
    const reader = file.stream().getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      await out.write(value);
    }
  } finally {
    await out.close();
  }
  return true;
}

/** Desktop notification, e.g. when a transfer finishes. Silently does nothing if not allowed. */
export async function notify(title: string, body: string): Promise<void> {
  if (!isTauri()) return;
  try {
    const n = await import('@tauri-apps/plugin-notification');
    if (!(await n.isPermissionGranted()) && (await n.requestPermission()) !== 'granted') return;
    n.sendNotification({ title, body });
  } catch {
    /* notifications are a nicety */
  }
}
