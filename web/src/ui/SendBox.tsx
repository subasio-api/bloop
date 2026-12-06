import { useState } from 'react';
import { useDropzone } from 'react-dropzone';
import { AnimatePresence, motion } from 'motion/react';
import { Paperclip, Send } from 'lucide-react';
import { isIOS } from '../lib/env.ts';
import { current, useTargets } from './hooks.ts';
import { formatSize } from './bits.tsx';

const BIG_FOR_IPHONE = 1024 ** 3;

export function SendBox() {
  const targets = useTargets();
  const [text, setText] = useState('');
  const [whoosh, setWhoosh] = useState(0);
  const none = targets.length === 0;

  const sendFiles = (files: File[]) => {
    if (none || !files.length) return;
    const big = files.find((f) => f.size > BIG_FOR_IPHONE);
    if (
      big &&
      targets.some((t) => isIOS(t.kind)) &&
      !confirm(
        `${big.name} is ${formatSize(big.size)}. iPhones and iPads may run out of browser storage for files this big. Send anyway?`,
      )
    )
      return;
    current.mesh?.sendFiles(files);
    setWhoosh((n) => n + 1);
  };
  const sendText = () => {
    if (none || !text.trim()) return;
    current.mesh?.sendText(text);
    setText('');
    setWhoosh((n) => n + 1);
  };
  const { getRootProps, getInputProps, isDragActive, open } = useDropzone({
    onDrop: sendFiles,
    noClick: true,
    noKeyboard: true,
  });

  return (
    <section
      {...getRootProps()}
      aria-label="Send files or text"
      className={`relative overflow-hidden rounded-[1.75rem] border-[3px] border-dashed p-4 text-text shadow-[var(--elev)] transition-colors sm:p-6 ${isDragActive ? 'border-lime bg-[color-mix(in_srgb,var(--c-lime)_30%,var(--card))]' : 'border-violet bg-card'}`}
    >
      <input {...getInputProps()} data-testid="file-input" />
      <textarea
        value={text}
        onChange={(e) => setText(e.target.value)}
        onPaste={(e) => {
          const files = [...e.clipboardData.files];
          if (files.length) {
            e.preventDefault();
            sendFiles(files);
          }
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault();
            sendText();
          }
        }}
        rows={2}
        aria-label="Message or text to send"
        placeholder={
          none ? 'Tick someone above to send to them' : 'Drop files here, paste, or type text…'
        }
        className="w-full resize-none bg-transparent text-lg text-text outline-none placeholder:text-muted"
      />
      <div className="mt-3 flex flex-wrap items-center gap-3">
        <button onClick={open} disabled={none} className="btn btn-quiet">
          <Paperclip size={18} /> Pick files
        </button>
        <span className="text-sm font-bold text-muted">
          {none ? 'Nobody selected' : `To ${targets.length} device${targets.length > 1 ? 's' : ''}`}
        </span>
        <button
          onClick={sendText}
          disabled={none || !text.trim()}
          className="btn tone-pink ml-auto px-7 py-2.5 text-2xl"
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
