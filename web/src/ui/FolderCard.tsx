import { motion } from 'motion/react';
import { Check, Download, Folder, X } from 'lucide-react';
import { memo, useState } from 'react';
import { clearTransferError, patch, type InboxItem } from '../store.ts';
import { forget } from '../lib/storage.ts';
import { tint } from '../lib/people.ts';
import { formatSize } from './bits.tsx';
import { current, usePersonOf } from './hooks.ts';
import { saveReceivedFolder, toSave } from './saveFolder.ts';

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/**
 * A received folder as one card: how many files and how far along, Accept or Decline for all of
 * it (when asked first), then "Save folder", which keeps the folders inside it.
 */
export const FolderCard = memo(function FolderCard({ name, items }: { name: string; items: InboxItem[] }) {
  const person = usePersonOf()(items[0].from);
  const [saving, setSaving] = useState(false);
  const files = items.map((i) => i.file!);
  const size = files.reduce((n, f) => n + f.size, 0);
  const received = files.reduce((n, f) => n + (f.status === 'done' ? f.size : f.received), 0);
  const count = (s: string) => files.filter((f) => f.status === s).length;
  const offered = count('offered');
  const done = count('done');
  const bad = count('bad');
  const unsaved = toSave(items).length;
  const allKept = done > 0 && done + bad === files.length && files.every((f) => f.status !== 'done' || f.kept);
  // The folder's later files, still to be offered, follow the same answer.
  const answer = (accept: boolean) => () => {
    const { from, file } = items[0];
    current.mesh?.receiver.answerFolder(from, file!.batch!, file!.folder!, accept);
  };
  const save = async () => {
    setSaving(true);
    await saveReceivedFolder(name, items).finally(() => setSaving(false));
  };
  const dismiss = async () => {
    const ids = new Set(items.map((i) => i.id));
    for (const i of items) {
      if (i.file?.status === 'offered') current.mesh?.receiver.declineOffer(i.id);
      if (i.file?.status === 'receiving') current.mesh?.receiver.cancel(i.id);
      else if (i.file?.store) await forget(i.file.store).catch(() => {});
      clearTransferError(i.id, 'receive');
    }
    patch((s) => ({ inbox: s.inbox.filter((i) => !ids.has(i.id)) }));
  };
  return (
    <motion.div
      initial={{ opacity: 0, y: 16, scale: 0.96 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.9 }}
      data-testid="inbox-folder"
      className="flex items-start gap-3 rounded-xl border p-4 text-text"
      style={{ borderColor: person.color, background: tint(person.color, 22), boxShadow: `0 4px 0 ${person.color}` }}
    >
      <div className="min-w-0 flex-1">
        <div className="text-xs font-bold text-muted">
          <span className="font-extrabold text-text">{person.name}</span> sent a folder
        </div>
        <div className="mt-1 flex items-center gap-2">
          <Folder size={18} aria-hidden />
          <span className="truncate font-medium" data-testid="folder-name">
            {name}
          </span>
          <span className="text-sm text-muted" data-testid="folder-count">
            {plural(files.length, 'file')} · {formatSize(size)}
          </span>
        </div>
        <p className="mt-1 text-xs font-bold text-muted" role="status" data-testid="folder-progress">
          {offered
            ? `${person.name} wants to send you ${plural(offered, 'file')}`
            : allKept
              ? 'Saved'
              : `${done} of ${files.length} arrived${bad ? ` · ${bad} didn’t arrive` : ''}`}
        </p>
        {done + bad < files.length && !offered && (
          <div
            className="mt-2 h-3 overflow-hidden rounded-full border-2 border-edge bg-card"
            role="progressbar"
            aria-valuenow={Math.round((received / Math.max(1, size)) * 100)}
          >
            <div
              className="h-full rounded-full transition-[width]"
              style={{ width: `${(received / Math.max(1, size)) * 100}%`, background: person.color }}
            />
          </div>
        )}
      </div>
      {offered > 0 && (
        <div className="flex flex-wrap gap-2 self-center">
          <button
            data-testid="folder-accept"
            onClick={answer(true)}
            className="btn tone-lime min-h-11 !py-1.5"
          >
            Accept
          </button>
          <button
            data-testid="folder-decline"
            onClick={answer(false)}
            className="btn-ghost min-h-11 !py-1.5"
          >
            Decline
          </button>
        </div>
      )}
      {!offered && unsaved > 0 && done + bad === files.length && (
        <button data-testid="folder-save" onClick={() => void save()} disabled={saving} className="btn tone-lime !py-1.5">
          <Download size={16} /> {saving ? 'Saving…' : 'Save folder'}
        </button>
      )}
      {allKept && <Check size={20} className="self-center" aria-label="Saved" />}
      <button onClick={() => void dismiss()} aria-label="Remove" className="btn-ghost !p-2">
        <X size={16} />
      </button>
    </motion.div>
  );
});
