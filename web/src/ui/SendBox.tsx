import { useState } from 'react';
import { useDropzone } from 'react-dropzone';
import { AnimatePresence, motion } from 'motion/react';
import { Paperclip, Send } from 'lucide-react';
import { current, useTargets } from './hooks.ts';
import { sendFilesTo } from './send.ts';
import { RecipientPicker } from './RecipientPicker.tsx';

export function SendBox() {
  const targets = useTargets();
  const [text, setText] = useState('');
  const [whoosh, setWhoosh] = useState(0);
  const none = targets.length === 0;
  const empty = !text.trim();
  // Why Send is greyed out, in plain words.
  const why = none ? 'Pick someone first' : empty ? 'Add a file or message' : '';

  const sendFiles = (files: File[]) => {
    if (none) return;
    if (sendFilesTo(files, targets.map((t) => t.key))) setWhoosh((n) => n + 1);
  };
  const sendText = () => {
    if (none || !text.trim()) return;
    current.mesh?.sendText(text);
    setText('');
    setWhoosh((n) => n + 1);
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
      className={`relative overflow-hidden rounded-xl border border-dashed p-4 text-text shadow-[var(--elev)] sm:p-6 border-violet bg-card`}
    >
      <input {...getInputProps()} data-testid="file-input" />
      <label htmlFor="send-text" className="mb-1 block text-sm font-bold text-muted">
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
        rows={2}
        aria-label="Message or text to send"
        placeholder={
          none ? 'Tap someone above to pick them' : 'Drop files anywhere, or type text for them to copy'
        }
        className="w-full resize-none bg-transparent text-lg text-text outline-none placeholder:text-muted"
      />
      <div className="mt-3">
        <RecipientPicker />
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-3">
        <button
          onClick={open}
          disabled={none}
          title={none ? 'Pick someone first' : 'Choose files to send'}
          className="btn btn-quiet"
        >
          <Paperclip size={18} /> Choose files
        </button>
        {why && (
          <span data-testid="send-why" role="status" className="ml-auto text-sm font-bold text-muted">
            {why}
          </span>
        )}
        <button
          onClick={sendText}
          disabled={!!why}
          title={why || 'Send (Enter)'}
          className={`btn tone-pink px-7 py-2.5 text-2xl ${why ? '' : 'ml-auto'}`}
        >
          <Send size={22} /> Send
        </button>
      </div>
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
