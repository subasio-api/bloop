import { create } from 'zustand';
import { useBloop } from '../store.ts';
import { isIOS } from '../platform/device.ts';
import { droppedFiles } from '../platform/dropFolders.ts';
import { inFolder, type Outgoing } from '../transfer/outgoing.ts';
import { loadOutbox, outbox } from '../transfer/outboxStore.ts';
import { current } from './hooks.ts';
import { formatSize } from './bits.tsx';

const BIG_FOR_IPHONE = 1024 ** 3;

/** The files of a drop, folders and all (each file inside a folder keeps its folder). */
export const filesOfDrop = (dt: DataTransfer | null): Promise<Outgoing[]> =>
  droppedFiles(dt).then((d) => d.map(({ file, path }) => inFolder(file, path)));
/** How long a pasted item waits, with an Undo, before it is sent. */
const UNDO_MS = 3000;

/** Sends files to these device keys now. Asks first if a huge file is headed for an iPhone. */
export function sendFilesTo(files: Outgoing[], keys: string[]): boolean {
  if (!files.length || !keys.length) return false;
  const { known } = useBloop.getState();
  const big = files.find((f) => f.size > BIG_FOR_IPHONE);
  if (
    big &&
    keys.some((k) => known[k] && isIOS(known[k].kind)) &&
    !confirm(
      `${big.name} is ${formatSize(big.size)}. iPhones and iPads may run out of browser storage for files this big. Send anyway?`,
    )
  )
    return false;
  void current.mesh?.sendFiles(files, keys);
  return true;
}

export interface Notice {
  id: number;
  text: string;
  /** Present while the item is still waiting to be sent. */
  undo?: () => void;
}

export const useNotice = create<{ notice?: Notice }>(() => ({}));

let seq = 0;
let timer: number | undefined;

export const notify = (text: string) => show(text);

function show(text: string, undo?: () => void, ms = 2500) {
  window.clearTimeout(timer);
  const id = ++seq;
  useNotice.setState({ notice: { id, text, undo } });
  timer = window.setTimeout(() => {
    if (useNotice.getState().notice?.id === id) useNotice.setState({ notice: undefined });
  }, ms);
}

export const hideNotice = () => {
  window.clearTimeout(timer);
  useNotice.setState({ notice: undefined });
};

const plural = (n: number, one: string) => `${n} ${one}${n > 1 ? 's' : ''}`;

/** Files or text pasted or dropped on the window: sent to the current selection after a short Undo. */
export function queueSend(item: { files: Outgoing[] } | { text: string }) {
  const keys = current.mesh?.targets() ?? [];
  if (!keys.length) {
    show('Pick someone first, then try again.');
    return;
  }
  const what =
    'files' in item
      ? item.files.length === 1
        ? item.files[0].name
        : plural(item.files.length, 'file')
      : 'your text';
  const who = keys.length === 1 ? '1 device' : `${keys.length} devices`;
  const send = () => {
    hideNotice();
    if ('files' in item) sendFilesTo(item.files, keys);
    else current.mesh?.sendText(item.text, keys);
  };
  const wait = window.setTimeout(send, UNDO_MS);
  show(
    `Sending ${what} to ${who}…`,
    () => {
      window.clearTimeout(wait);
      show('Cancelled. Nothing was sent.');
    },
    UNDO_MS + 200,
  );
}

/** Files for saved people who aren't here: kept on this device, sent as soon as they join. */
export async function queueLater(files: Outgoing[], keys: string[]): Promise<void> {
  try {
    await loadOutbox();
    for (const key of keys) for (const f of files) await outbox.queue(key, f);
    show(
      files.length === 1
        ? `${files[0].name} will go when they join.`
        : `${plural(files.length, 'file')} will go when they join.`,
    );
  } catch (e) {
    console.warn('bloop: could not keep files for later', e);
    show('Could not keep that to send later.');
  }
}
