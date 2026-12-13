import { Check, FileUp, Folder, X } from 'lucide-react';
import { memo, useState } from 'react';
import { canRename, ended, forgetSent, useSent, type SentItem, type SentState } from '../transfer/sentLog.ts';
import { formatSize } from './bits.tsx';
import { folderRows } from './folderRows.ts';
import { current, usePersonOf } from './hooks.ts';
import { notify, sendFilesTo } from './send.ts';

const WORDS: Record<SentState, string> = {
  queued: 'Waiting to send',
  offered: 'Waiting for Accept',
  sending: 'Sending',
  done: 'Delivered',
  saved: 'Saved',
  declined: 'Not taken',
  failed: 'Didn’t arrive',
};

/** Where a group of files is for one device: the least far along, then the worst ending. */
function stateOf(states: SentState[]): SentState {
  for (const s of ['queued', 'offered', 'sending', 'failed', 'declined', 'done'] as const)
    if (states.includes(s)) return s;
  return 'saved';
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/**
 * Files sent this visit: each one (or each folder) with where it is for every device, and its
 * "Saved" receipts. While waiting: "Send this first" and "Rename for this transfer". Once
 * finished: "Send again" to whoever is picked now. Kept in memory only.
 */
export function Sent() {
  const items = useSent((s) => s.items);
  if (!items.length) return null;
  const finished = items.filter((i) => Object.values(i.to).every(ended));
  return (
    <section aria-label="Sent" className="mt-2 flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-bold text-muted">Sent this visit</h3>
        {finished.length > 0 && (
          <button
            onClick={() => forgetSent(new Set(finished.map((i) => i.id)))}
            className="btn-ghost !py-1 text-sm"
          >
            Hide finished
          </button>
        )}
      </div>
      {folderRows(items, (i) => i, () => '').map((r) =>
        r.kind === 'folder' ? (
          <SentCard key={r.key} title={r.name} items={r.items} folder />
        ) : (
          // What was sent keeps no drop: a bundle can't come up here, its files would show one by one.
          (r.kind === 'one' ? [r.item] : r.items).map((i) => (
            <SentCard key={i.id} title={i.name} items={[i]} folder={false} />
          ))
        ),
      )}
    </section>
  );
}

const SentCard = memo(function SentCard({ title, items, folder }: { title: string; items: SentItem[]; folder: boolean }) {
  const personOf = usePersonOf();
  const [renaming, setRenaming] = useState<string | null>(null);
  const keys = [...new Set(items.flatMap((i) => Object.keys(i.to)))];
  const states = keys.map((k) => [k, stateOf(items.flatMap((i) => (i.to[k] ? [i.to[k]] : [])))] as const);
  const all = states.map(([, s]) => s);
  const waiting = items.some((i) => Object.values(i.to).includes('queued'));
  const over = all.every(ended);
  const ids = items.map((i) => i.id);
  const size = items.reduce((n, i) => n + i.size, 0);
  const single = !folder ? items[0] : undefined;
  const rename = () => {
    if (!single || renaming === null) return;
    if (renaming.trim() && renaming.trim() !== single.name && !current.mesh?.sender.rename(single.id, renaming))
      notify('Too late to rename: it was already accepted.');
    setRenaming(null);
  };
  const again = () => {
    const picked = current.mesh?.targets() ?? [];
    if (!picked.length) return notify('Pick someone first, then try again.');
    sendFilesTo(
      items.map((i) => i.file),
      picked,
    );
  };
  return (
    <div data-testid={folder ? 'sent-folder' : 'sent-file'} className="flex items-start gap-3 rounded-xl border border-edge bg-card p-3 text-text">
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          {folder ? <Folder size={18} aria-hidden /> : <FileUp size={18} aria-hidden />}
          {renaming !== null ? (
            <input
              autoFocus
              data-testid="rename-input"
              aria-label="New name for this transfer"
              value={renaming}
              onChange={(e) => setRenaming(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') rename();
                if (e.key === 'Escape') setRenaming(null);
              }}
              onBlur={rename}
              className="min-w-0 flex-1 rounded-md border border-edge bg-transparent px-2 py-1"
            />
          ) : (
            <span className="truncate font-medium" data-testid="sent-name">
              {title}
            </span>
          )}
          <span className="shrink-0 text-sm text-muted">
            {folder ? `${plural(items.length, 'file')} · ` : ''}
            {formatSize(size)}
          </span>
        </div>
        <ul className="mt-1 flex flex-wrap gap-x-3 gap-y-1 text-xs font-bold text-muted">
          {states.map(([k, s]) => (
            <li key={k} data-testid="sent-to" data-state={s} className="flex items-center gap-1">
              <span className="text-text">{personOf(k).name}:</span> {WORDS[s]}
              {s === 'saved' && <Check size={14} aria-hidden />}
            </li>
          ))}
        </ul>
      </div>
      <div className="flex flex-wrap justify-end gap-1 self-center">
        {waiting && (
          <button data-testid="send-first" onClick={() => current.mesh?.sender.first(ids)} className="btn-ghost !py-1.5">
            Send this first
          </button>
        )}
        {single && canRename(single) && renaming === null && (
          <button data-testid="rename" onClick={() => setRenaming(single.name)} className="btn-ghost !py-1.5">
            Rename
          </button>
        )}
        {over && (
          <button data-testid="send-again" onClick={again} className="btn-ghost !py-1.5">
            Send again
          </button>
        )}
        {over && (
          <button onClick={() => forgetSent(new Set(ids))} aria-label="Hide from the list" className="btn-ghost !p-2">
            <X size={16} />
          </button>
        )}
      </div>
    </div>
  );
});
