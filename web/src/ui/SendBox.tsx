import { lazy, Suspense, useRef, useState } from 'react';
import { useDropzone } from 'react-dropzone';
import { AnimatePresence, motion } from 'motion/react';
import { FolderUp, Images, Paperclip, Send, ShieldCheck } from 'lucide-react';
import { canPickFolder } from '../platform/dropFolders.ts';
import { hasNativeFiles, pickNativeFiles } from '../platform/nativeFiles.ts';
import { nativeTransfers } from '../platform/nativeTransfer.ts';
import { nativeFiles, nativeFilesAndFolders, type Outgoing } from '../transfer/outgoing.ts';
import { sendAnyway, usePacing } from '../transfer/pacing.ts';
import { current, useDevices, useTargets } from './hooks.ts';
import { queueLater, sendFilesTo } from './send.ts';
import { useBloop } from '../store.ts';
import { RecipientPicker } from './RecipientPicker.tsx';

const PrivacyTools = lazy(() => import('./privacy/PrivacyTools.tsx'));
const ShareTools = lazy(() => import('./share/ShareTools.tsx'));

export function SendBox() {
  const [tools, setTools] = useState(false);
  const [share, setShare] = useState(false);
  const holding = usePacing((s) => s.holding);
  const targets = useTargets();
  const folderInput = useRef<HTMLInputElement>(null);
  const [folders] = useState(canPickFolder);
  const nobody = useDevices().length === 0;
  const [text, setText] = useState('');
  const [whoosh, setWhoosh] = useState(0);
  const none = targets.length === 0;
  const empty = !text.trim();
  // Why Send is greyed out, in plain words.
  const why = none ? (nobody ? 'Nobody to send to yet' : 'Pick someone first') : empty ? 'Add a file or message' : '';

  // Saved people who aren't here but were picked: their files wait on this device.
  const here = useDevices().map((d) => d.key);
  const later = useBloop((s) => s.later).filter((k) => !here.includes(k));
  const sendFiles = (files: Outgoing[]) => {
    if ((none && !later.length) || !files.length) return;
    const now =
      !none &&
      sendFilesTo(
        files,
        targets.map((t) => t.key),
      );
    if (later.length) void queueLater(files, later);
    if (now || later.length) setWhoosh((n) => n + 1);
  };
  const sendText = () => {
    if (none || !text.trim()) return;
    current.mesh?.sendText(text);
    setText('');
    setWhoosh((n) => n + 1);
  };
  // The desktop app picks paths, so Rust reads the files (and can send them app to app).
  const pick = async () => {
    if (!hasNativeFiles()) return open();
    const entries = await pickNativeFiles();
    if (entries) sendFiles(nativeFiles(entries));
  };
  // The same for a folder: Rust lists what is inside, and each file keeps its folders.
  const pickFolder = async () => {
    if (!hasNativeFiles()) return folderInput.current?.click();
    const entries = await pickNativeFiles({ directory: true });
    if (entries?.length) sendFiles(await nativeFilesAndFolders(entries, nativeTransfers()));
  };
  const { getRootProps, getInputProps, open } = useDropzone({
    onDrop: sendFiles,
    noClick: true,
    noKeyboard: true,
    // Dropping is handled for the whole window (DropAnywhere), so the box only opens the picker.
    noDrag: true,
    // Its default marks every drop as handled, which would hide orb drops from the window handler.
    preventDropOnDocument: false,
  });

  return (
    <section
      {...getRootProps()}
      aria-label="Send files or text"
      className={`relative overflow-hidden rounded-xl border border-dashed border-violet bg-card p-3 text-text shadow-[var(--elev)]`}
    >
      <input {...getInputProps()} data-testid="file-input" />
      {folders && (
        <input
          ref={folderInput}
          type="file"
          hidden
          multiple
          data-testid="folder-input"
          {...{ webkitdirectory: '' }}
          onChange={(e) => {
            // Each file knows its path inside the folder (`webkitRelativePath`), so the folders go too.
            const files = [...(e.target.files ?? [])];
            e.target.value = '';
            sendFiles(files);
          }}
        />
      )}
      <label htmlFor="send-text" className="block text-sm font-bold text-muted">
        Send text to copy
      </label>
      <textarea
        id="send-text"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault();
            sendText();
          }
        }}
        rows={1}
        aria-label="Message or text to send"
        placeholder={
          none
            ? nobody
              ? 'Nobody to send to yet'
              : 'Tap a name below to pick who gets it'
            : 'Type text, or drop files anywhere'
        }
        className="w-full resize-none bg-transparent text-lg text-text outline-none placeholder:text-muted"
      />
      <div className="mt-2 flex flex-wrap items-center gap-2">
        {/* With many people the chips scroll, so the buttons never leave the screen. */}
        <div className="max-h-[6.5rem] min-w-0 overflow-y-auto p-0.5 max-sm:w-full">
          <RecipientPicker />
        </div>
        <button
          onClick={() => void pick()}
          disabled={none && !later.length}
          title={none && !later.length ? 'Pick someone first' : 'Choose files to send'}
          className="btn btn-quiet ml-auto max-sm:ml-0 max-sm:!px-3"
        >
          {/* On a phone the four tools are icons in one row, so the room keeps the screen. */}
          <Paperclip size={18} /> <span className="max-sm:sr-only">Choose files</span>
        </button>
        {folders && (
          <button
            onClick={() => void pickFolder()}
            disabled={none && !later.length}
            title={none && !later.length ? 'Pick someone first' : 'Choose a folder to send, with the folders inside it'}
            className="btn btn-quiet max-sm:!px-3"
          >
            <FolderUp size={18} /> <span className="max-sm:sr-only">Choose folder</span>
          </button>
        )}
        <button
          onClick={() => setTools(true)}
          title="Clean a link, strip photo details, cover or crop a picture"
          className="btn btn-quiet max-sm:!px-3"
        >
          {/* Icon only, so the row stays one line and the bar fits a laptop or phone screen. */}
          <ShieldCheck size={18} /> <span className="sr-only">Privacy tools</span>
        </button>
        <button
          onClick={() => setShare(true)}
          title="Send previews before the originals, or pack files and a note as one handoff"
          className="btn btn-quiet max-sm:!px-3"
        >
          <Images size={18} /> <span className="sr-only">Previews and handoff</span>
        </button>
        {why && (
          <span
            data-testid="send-why"
            role="status"
            className="text-sm font-bold text-muted max-sm:sr-only"
          >
            {why}
          </span>
        )}
        <button
          onClick={sendText}
          disabled={!!why}
          title={why || 'Send (Enter)'}
          className="btn tone-pink px-6 text-lg max-sm:ml-auto max-sm:!px-4"
        >
          <Send size={20} /> Send
        </button>
      </div>
      {holding && (
        <p data-testid="hold-note" role="status" className="mt-2 text-sm font-bold text-muted">
          Sending is on hold: this looks like mobile data.{' '}
          <button className="underline" onClick={() => sendAnyway()}>
            Send anyway
          </button>
        </p>
      )}
      {tools && (
        <Suspense fallback={null}>
          <PrivacyTools onClose={() => setTools(false)} />
        </Suspense>
      )}
      {share && (
        <Suspense fallback={null}>
          <ShareTools onClose={() => setShare(false)} />
        </Suspense>
      )}
      <AnimatePresence>
        {whoosh > 0 && (
          <motion.div
            key={whoosh}
            initial={{ x: '-40%', opacity: 1 }}
            animate={{ x: '420%', opacity: [1, 1, 0] }}
            transition={{ duration: 0.5, ease: 'easeOut' }}
            className="pointer-events-none absolute inset-y-0 left-0 w-1/4 -skew-x-12"
            style={{
              background:
                'linear-gradient(90deg, transparent, var(--c-violet), var(--c-pink), var(--c-sunny), transparent)',
              opacity: 0.75,
            }}
            aria-hidden
          />
        )}
      </AnimatePresence>
    </section>
  );
}
