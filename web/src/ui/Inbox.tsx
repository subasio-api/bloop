import { AnimatePresence, motion } from 'motion/react';
import { Copy, Download, FileIcon, X } from 'lucide-react';
import { patch, useBloop, type InboxItem } from '../store.ts';
import { forget, saveFile, storedFile } from '../lib/storage.ts';
import { formatSize } from './bits.tsx';
import { tint } from '../lib/people.ts';
import { CopyButton } from './CopyButton.tsx';
import { usePersonOf } from './hooks.ts';

export function Inbox() {
  const inbox = useBloop((s) => s.inbox);
  if (!inbox.length) return null;
  return (
    <section aria-label="Received and sent" className="flex flex-col gap-3">
      <h2 className="font-display text-2xl">This session</h2>
      <AnimatePresence initial={false}>
        {inbox.map((i) => (
          <Item key={i.id} item={i} />
        ))}
      </AnimatePresence>
    </section>
  );
}

function Item({ item }: { item: InboxItem }) {
  const person = usePersonOf()(item.from);
  const f = item.file;
  const dismiss = async () => {
    if (f) await forget(f.store);
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== item.id) }));
  };
  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 16, scale: 0.96 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.9 }}
      data-testid={f ? 'inbox-file' : 'inbox-text'}
      className="flex items-start gap-3 rounded-2xl border-[3px] p-4 text-text"
      style={{
        borderColor: person.color,
        background: tint(person.color, 22),
        boxShadow: `0 4px 0 ${person.color}`,
      }}
    >
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5 text-xs font-bold text-muted">
          <span
            className="size-3 rounded-full border-2 border-edge"
            style={{ background: person.color }}
          />
          <span className="font-extrabold text-text">{person.name}</span> ·{' '}
          {new Date(item.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
        </div>
        {item.text !== undefined && (
          <p className="mt-1 whitespace-pre-wrap break-words text-lg">{item.text}</p>
        )}
        {f && (
          <div className="mt-1">
            <div className="flex items-center gap-2">
              <FileIcon size={18} /> <span className="truncate font-medium">{f.name}</span>{' '}
              <span className="text-sm text-muted">{formatSize(f.size)}</span>
            </div>
            {f.status === 'receiving' && (
              <div
                className="mt-2 h-3 overflow-hidden rounded-full border-2 border-edge bg-card"
                role="progressbar"
                aria-valuenow={Math.round((f.received / Math.max(1, f.size)) * 100)}
              >
                <div
                  className="h-full rounded-full transition-[width]"
                  style={{
                    width: `${(f.received / Math.max(1, f.size)) * 100}%`,
                    background: person.color,
                  }}
                />
              </div>
            )}
            {f.status === 'bad' && (
              <p className="mt-1 text-sm font-bold">
                The file arrived damaged and was discarded. Ask them to send it again.
              </p>
            )}
          </div>
        )}
      </div>
      {item.text !== undefined && (
        <CopyButton text={item.text} label="Copy" icon={<Copy size={16} />} className="text-sm" />
      )}
      {f?.status === 'done' && (
        <button
          data-testid="save"
          onClick={async () => saveFile(await storedFile(f.store, f.name, f.mime))}
          className="btn tone-lime !py-1.5"
        >
          <Download size={16} /> Save
        </button>
      )}
      <button onClick={dismiss} aria-label="Remove" className="btn-ghost !p-2">
        <X size={16} />
      </button>
    </motion.div>
  );
}
