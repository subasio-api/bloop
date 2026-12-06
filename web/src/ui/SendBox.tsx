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
    if (big && targets.some((t) => isIOS(t.kind)) && !confirm(`${big.name} is ${formatSize(big.size)}. iPhones and iPads may run out of browser storage for files this big. Send anyway?`)) return;
    current.mesh?.sendFiles(files);
    setWhoosh((n) => n + 1);
  };
  const sendText = () => {
    if (none || !text.trim()) return;
    current.mesh?.sendText(text);
    setText('');
    setWhoosh((n) => n + 1);
  };
  const { getRootProps, getInputProps, isDragActive, open } = useDropzone({ onDrop: sendFiles, noClick: true, noKeyboard: true });

  return (
    <section
      {...getRootProps()}
      aria-label="Send files or text"
      className={`relative overflow-hidden rounded-3xl border-2 border-dashed p-4 transition-colors sm:p-6 ${isDragActive ? 'border-lime bg-lime/10' : 'border-line bg-panel/60'}`}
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
        placeholder={none ? 'Tick someone above to send to them' : 'Drop files here, paste, or type text…'}
        className="w-full resize-none bg-transparent text-lg outline-none placeholder:text-muted"
      />
      <div className="mt-3 flex flex-wrap items-center gap-3">
        <button onClick={open} disabled={none} className="flex items-center gap-2 rounded-xl border border-line px-4 py-2 disabled:opacity-40"><Paperclip size={18} /> Pick files</button>
        <span className="text-sm text-muted">{none ? 'Nobody selected' : `To ${targets.length} device${targets.length > 1 ? 's' : ''}`}</span>
        <button onClick={sendText} disabled={none || !text.trim()} className="ml-auto flex items-center gap-2 rounded-xl bg-gradient-to-r from-violet to-coral px-5 py-2 font-semibold disabled:opacity-40">
          <Send size={18} /> Send
        </button>
      </div>
      <AnimatePresence>
        {whoosh > 0 && (
          <motion.div
            key={whoosh}
            initial={{ opacity: 1, y: 0, scale: 1 }}
            animate={{ opacity: 0, y: -160, scale: 0.4 }}
            transition={{ duration: 0.6, ease: 'easeIn' }}
            className="pointer-events-none absolute bottom-6 right-10 text-coral"
            aria-hidden
          >
            <Send size={36} />
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
}
