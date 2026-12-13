import { useState } from 'react';
import { handoffFolder, startHereNote } from '../../preview/layout.ts';
import { inFolder } from '../../transfer/outgoing.ts';
import { formatSize } from '../bits.tsx';
import { sendFilesTo } from '../send.ts';

/** Pack files and a "start here" note into one folder that goes, and is accepted, as one delivery. */
export function HandoffTool({ keys }: { keys: string[] }) {
  const [title, setTitle] = useState('');
  const [message, setMessage] = useState('');
  const [files, setFiles] = useState<File[]>([]);
  const total = files.reduce((n, f) => n + f.size, 0);

  const send = () => {
    const folder = handoffFolder(title);
    const note = new File([startHereNote(title, message, files)], 'START HERE.txt', { type: 'text/plain' });
    const pack = [note, ...files.map((f) => new File([f], f.name, { type: f.type }))];
    if (sendFilesTo(pack.map((f) => inFolder(f, `${folder}/${f.name}`)), keys)) {
      setFiles([]);
      setMessage('');
    }
  };

  return (
    <div className="space-y-3">
      <label className="block text-sm font-bold text-muted" htmlFor="handoff-title">
        Name of the handoff
      </label>
      <input
        id="handoff-title"
        value={title}
        onChange={(e) => setTitle(e.target.value)}
        maxLength={80}
        className="w-full rounded-lg border border-edge bg-transparent p-2 text-text"
        placeholder="Q3 plan"
      />
      <label className="block text-sm font-bold text-muted" htmlFor="handoff-note">
        Note for “start here” (optional)
      </label>
      <textarea
        id="handoff-note"
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        rows={3}
        className="w-full rounded-lg border border-edge bg-transparent p-2 text-text"
        placeholder="What to open first, what to do…"
      />
      <label className="block text-sm font-bold text-muted" htmlFor="handoff-files">
        Choose the files
      </label>
      <input
        id="handoff-files"
        data-testid="handoff-input"
        type="file"
        multiple
        onChange={(e) => setFiles([...(e.target.files ?? [])])}
      />
      {files.length > 0 && (
        <p data-testid="handoff-report" className="text-sm">
          {files.length} file{files.length > 1 ? 's' : ''} ({formatSize(total)}) and a START HERE note go as one folder,
          “{handoffFolder(title)}”, with one Accept.
        </p>
      )}
      <button
        className="btn tone-pink"
        disabled={!files.length || !keys.length}
        title={keys.length ? 'Send the handoff' : 'Pick someone first'}
        onClick={send}
      >
        Send handoff
      </button>
    </div>
  );
}
