/**
 * Folders inside a sent folder: the path a file sits at, relative to what was picked, as
 * `Photos/2024`. Pure. The sender only offers paths that pass [`folderParts`]; the receiver checks
 * again and refuses a file whose path could leave the folder it saves into (`..`, an absolute
 * path, a drive letter, a backslash), as `filelayer/src/manifest_entry.rs` does for the app.
 */

/** Deepest folder path accepted, as `MAX_DEPTH` in `filelayer/src/manifest_entry.rs` (which counts the file too). */
export const MAX_FOLDER_DEPTH = 63;
/** Longest folder name, in characters. */
const MAX_PART = 255;

/**
 * The folders of a path as a list, or null if any of it is unsafe: empty, absolute, a drive or
 * share, `.` or `..`, a backslash, control characters, too deep or too long. Never cleaned into
 * something else: an unsafe path is refused whole.
 */
export function folderParts(path: unknown): string[] | null {
  if (typeof path !== 'string' || !path) return null;
  // Absolute (`/x`), a drive (`C:`), a share (`\\host`) or any backslash: Windows reads `\` as a separator.
  if (path.startsWith('/') || path.includes('\\') || /^[a-z]:/i.test(path)) return null;
  const parts = path.split('/');
  if (parts.length > MAX_FOLDER_DEPTH) return null;
  for (const p of parts) {
    // eslint-disable-next-line no-control-regex
    if (!p || p === '.' || p === '..' || p.length > MAX_PART || /[\u0000-\u001f\u007f]/.test(p))
      return null;
  }
  return parts;
}

/**
 * The folder a picked or dropped file sits in, from its path relative to what was picked
 * (`Photos/2024/cat.jpg` gives `Photos/2024`). A file on its own, or a path that isn't safe, gives
 * nothing: it is sent as a loose file.
 */
export function folderOfPath(relative: string): string | undefined {
  const parts = relative.replace(/^\/+/, '').split('/');
  parts.pop();
  const folder = parts.join('/');
  return folderParts(folder) ? folder : undefined;
}

/** The folder a transfer's files are grouped under: the first part of their path. */
export const topFolder = (path: string): string => path.split('/')[0];

/**
 * The `n`th other name for a taken one, as `numbered` in `net/src/safe_name.rs`: `photo.jpg` gives
 * `photo (1).jpg`; a folder (`keepExtension` false) `My.Folder` gives `My.Folder (1)`.
 */
export function numbered(name: string, n: number, keepExtension: boolean): string {
  if (!n) return name;
  const dot = name.lastIndexOf('.');
  return keepExtension && dot > 0
    ? `${name.slice(0, dot)} (${n})${name.slice(dot)}`
    : `${name} (${n})`;
}
