import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'motion/react';
import { Undo2, UploadCloud } from 'lucide-react';
import { watchNativeDrops } from '../platform/nativeFiles.ts';
import { nativeTransfers } from '../platform/nativeTransfer.ts';
import { nativeFilesAndFolders, type Outgoing } from '../transfer/outgoing.ts';
import { current, useTargets } from './hooks.ts';
import { filesOfDrop, hideNotice, notify, queueSend, sendFilesTo, useNotice } from './send.ts';

const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes('Files');
const editable = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));

/**
 * Drop a file anywhere in the window to send it to whoever is picked, or paste anywhere (with a
 * 3 second Undo). A drop onto an orb is handled by the orb, which marks the event as handled.
 */
export function DropAnywhere() {
  const [dragging, setDragging] = useState(false);
  const targets = useTargets();

  useEffect(() => {
    let depth = 0;
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth++;
      setDragging(true);
    };
    const over = (e: DragEvent) => {
      if (hasFiles(e)) e.preventDefault();
    };
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (!depth) setDragging(false);
    };
    const drop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = 0;
      setDragging(false);
      // Always stop the browser from opening the file in this tab.
      const handled = e.defaultPrevented;
      e.preventDefault();
      if (!handled)
        void filesOfDrop(e.dataTransfer).then((files) => files.length && queueDrop(files));
    };
    const paste = (e: ClipboardEvent) => {
      const files = [...(e.clipboardData?.files ?? [])];
      if (files.length) {
        e.preventDefault();
        queueSend({ files });
        return;
      }
      const text = e.clipboardData?.getData('text/plain') ?? '';
      if (text.trim() && !editable(e.target)) queueSend({ text });
    };
    // In the desktop app the window takes drops itself and gives paths (a `File` drop never fires).
    let stopNative: (() => void) | null = null;
    let gone = false;
    void watchNativeDrops({
      hover: setDragging,
      drop: (entries) => {
        // A dropped folder goes as the files inside it, keeping their folders.
        void nativeFilesAndFolders(entries, nativeTransfers()).then((files) => {
          if (files.length) queueDrop(files);
          else if (entries.length) notify('There is nothing to send in that.');
        });
      },
    }).then((stop) => (gone ? stop?.() : (stopNative = stop)));
    window.addEventListener('dragenter', enter);
    window.addEventListener('dragover', over);
    window.addEventListener('dragleave', leave);
    window.addEventListener('drop', drop);
    document.addEventListener('paste', paste);
    return () => {
      gone = true;
      stopNative?.();
      window.removeEventListener('dragenter', enter);
      window.removeEventListener('dragover', over);
      window.removeEventListener('dragleave', leave);
      window.removeEventListener('drop', drop);
      document.removeEventListener('paste', paste);
    };
  }, []);

  const notice = useNotice((s) => s.notice);
  return (
    <>
      <AnimatePresence>
        {dragging && (
          <motion.div
            data-testid="drop-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.12 }}
            className="pointer-events-none fixed inset-0 z-50 grid place-items-start justify-center border-[6px] border-dashed border-lime p-6"
            style={{ background: 'color-mix(in srgb, var(--c-lime) 16%, transparent)' }}
          >
            <p className="flex items-center gap-2 rounded-full border border-edge bg-card px-5 py-2 font-display text-xl text-text shadow-[var(--elev-lg)]">
              <UploadCloud size={22} />
              {targets.length
                ? `Drop to send to ${targets.length} selected`
                : 'Pick someone first, then drop'}
            </p>
          </motion.div>
        )}
      </AnimatePresence>
      <div className="pointer-events-none fixed inset-x-0 bottom-20 z-[60] flex justify-center px-4 lg:bottom-6">
        <AnimatePresence>
          {notice && (
            <motion.div
              role="status"
              data-testid="notice"
              initial={{ opacity: 0, y: 16, scale: 0.95 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 8 }}
              transition={{ duration: 0.16, ease: [0.2, 0.8, 0.2, 1] }}
              className="pointer-events-auto flex max-w-md items-center gap-3 rounded-full border border-edge bg-card py-2 pl-5 pr-2 font-bold text-text shadow-[var(--elev-lg)]"
            >
              <span className="min-w-0 truncate">{notice.text}</span>
              {notice.undo && (
                <button
                  onClick={() => {
                    notice.undo?.();
                  }}
                  className="btn btn-quiet !py-1"
                >
                  <Undo2 size={16} /> Undo
                </button>
              )}
              {!notice.undo && (
                <button onClick={hideNotice} className="btn-ghost !text-text" aria-label="Dismiss">
                  OK
                </button>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </>
  );
}

/** A file dropped on empty space goes straight to the picked people (no Undo: it was deliberate). */
function queueDrop(files: Outgoing[]) {
  const keys = current.mesh?.targets() ?? [];
  if (keys.length) sendFilesTo(files, keys);
  else notify('Pick someone first, then drop again.');
}
