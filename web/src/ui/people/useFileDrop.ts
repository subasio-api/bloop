import { useState, type DragEvent } from 'react';
import { filesOfDrop, sendFilesTo } from '../send.ts';

/** Files dropped from the computer onto a desk go to that person's devices. */
export function useFileDrop(keys: string[]) {
  const [over, setOver] = useState(false);
  return {
    over,
    handlers: {
      onDragOver: (e: DragEvent) => {
        if (![...e.dataTransfer.types].includes('Files')) return;
        e.preventDefault();
        setOver(true);
      },
      onDragLeave: (e: DragEvent) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
      },
      onDrop: (e: DragEvent) => {
        setOver(false);
        if (!e.dataTransfer.files.length) return;
        // Marks the drop as handled here, so the window-wide drop doesn't send it again.
        e.preventDefault();
        void filesOfDrop(e.dataTransfer).then((files) => sendFilesTo(files, keys));
      },
    },
  };
}
