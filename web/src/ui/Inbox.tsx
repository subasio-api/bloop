import { AnimatePresence, motion } from 'motion/react';
import {
  Archive,
  Copy,
  Download,
  File as FileGlyph,
  FileText,
  Film,
  Image as ImageGlyph,
  Music,
  X,
} from 'lucide-react';
import { Suspense, lazy, memo, useEffect, useRef, useState } from 'react';
import { addTransferError, clearTransferError, patch, useBloop, type InboxItem } from '../store.ts';
import { detailOf } from '../lib/debugInfo.ts';
import { reasonFor, sayReason } from '../lib/transferErrors.ts';
import { forget, saveFile, storedFile } from '../lib/storage.ts';
import { formatSize } from './bits.tsx';
import { tint } from '../lib/people.ts';
import { CopyButton } from './CopyButton.tsx';
import { current, usePersonOf } from './hooks.ts';
import { FoldedText } from './ShowMore.tsx';
import { OfferButtons } from './OfferButtons.tsx';

// Only a folder or a drop of several files needs these, so they come when one does.
const DropCard = lazy(() => import('./DropCard.tsx').then((m) => ({ default: m.DropCard })));
const FolderCard = lazy(() => import('./FolderCard.tsx').then((m) => ({ default: m.FolderCard })));
import { folderRows } from './folderRows.ts';
import { Sent } from './Sent.tsx';
import { ShowInFolder } from './ShowInFolder.tsx';

/**
 * Cards slide to make room only up to this many: each slide measures every card, so with a hundred
 * files arriving it made receiving them 4 times slower.
 */
const SLIDE_UP_TO = 12;

export function Inbox() {
  const inbox = useBloop((s) => s.inbox);
  return (
    <section aria-label="Received and sent" className="flex flex-col gap-3">
      <h2 className="font-display text-xl">Sent and received</h2>
      {!inbox.length && (
        <p className="text-sm text-muted">Files and text people send you show up here.</p>
      )}
      <AnimatePresence initial={false}>
        {folderRows(inbox, (i) => i.file, (i) => i.from).map((r) =>
          r.kind === 'one' ? (
            <Item key={r.item.id} item={r.item} slide={inbox.length <= SLIDE_UP_TO} />
          ) : r.kind === 'folder' ? (
            <Suspense key={r.key} fallback={null}>
              <FolderCard name={r.name} items={r.items} />
            </Suspense>
          ) : (
            <Suspense key={r.key} fallback={null}>
              <DropCard items={r.items} count={r.count}>
                {r.items.map((i) => (
                  <Item key={i.id} item={i} slide={false} />
                ))}
              </DropCard>
            </Suspense>
          ),
        )}
      </AnimatePresence>
      <Sent />
    </section>
  );
}

function TypeIcon({ mime, name }: { mime: string; name: string }) {
  const m = mime || '';
  const n = name.toLowerCase();
  if (m.startsWith('image/')) return <ImageGlyph size={18} aria-hidden />;
  if (m.startsWith('video/')) return <Film size={18} aria-hidden />;
  if (m.startsWith('audio/')) return <Music size={18} aria-hidden />;
  if (m === 'application/pdf' || m.startsWith('text/') || /\.(docx?|txt|md|pdf)$/.test(n))
    return <FileText size={18} aria-hidden />;
  if (/\.(zip|rar|7z|tar|gz)$/.test(n)) return <Archive size={18} aria-hidden />;
  return <FileGlyph size={18} aria-hidden />;
}

/** Bytes per second, smoothed over the progress updates seen so far. */
function useSpeed(received: number, active: boolean) {
  const last = useRef<{ at: number; bytes: number }>({ at: 0, bytes: received });
  const [speed, setSpeed] = useState(0);
  useEffect(() => {
    if (!active) return;
    const now = performance.now();
    if (!last.current.at) {
      last.current = { at: now, bytes: received };
      return;
    }
    const dt = (now - last.current.at) / 1000;
    const db = received - last.current.bytes;
    if (dt > 0.25 && db >= 0) {
      const inst = db / dt;
      setSpeed((s) => (s ? s * 0.6 + inst * 0.4 : inst));
      last.current = { at: now, bytes: received };
    }
  }, [received, active]);
  return active ? speed : 0;
}

const Item = memo(function Item({ item, slide }: { item: InboxItem; slide: boolean }) {
  const person = usePersonOf()(item.from);
  const f = item.file;
  const pick = useRef<HTMLInputElement>(null);
  const speed = useSpeed(f?.received ?? 0, f?.status === 'receiving');
  const dismiss = async () => {
    if (f?.store) await forget(f.store).catch(() => {});
    clearTransferError(item.id, 'receive');
    clearTransferError(item.id, 'save');
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== item.id) }));
  };
  const save = async () => {
    if (!f) return;
    clearTransferError(item.id, 'save');
    try {
      const how = await saveFile(await storedFile(f.store, f.name, f.mime));
      // Saved: the sender gets a "Saved" receipt.
      if (how !== 'cancelled') current.mesh?.receiver.kept(item.id);
    } catch (e) {
      addTransferError({
        id: item.id,
        dir: 'save',
        name: f.name,
        reason: sayReason(reasonFor(e) === 'read' ? 'read' : 'other', 'save'),
        detail: detailOf(e, 'save', { size: f.size, type: f.mime }),
        retry: () => void save(),
      });
    }
  };
  return (
    <motion.div
      layout={slide}
      initial={{ opacity: 0, y: 16, scale: 0.96 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, scale: 0.9 }}
      data-testid={f ? 'inbox-file' : item.ask ? 'inbox-ask' : 'inbox-text'}
      className="flex items-start gap-3 rounded-xl border p-4 text-text"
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
          <div className="mt-1 text-lg">
            <FoldedText text={item.text} />
          </div>
        )}
        {item.ask && (
          <div className="mt-1 text-lg">
            <p className="font-bold">{person.name} is asking for a file</p>
            {item.ask.note && <FoldedText text={item.ask.note} />}
            <input
              ref={pick}
              type="file"
              multiple
              hidden
              data-testid="ask-input"
              onChange={(e) => {
                const files = [...(e.target.files ?? [])];
                e.target.value = '';
                if (!files.length) return;
                void current.mesh?.sendFiles(files, [item.from]);
                void dismiss();
              }}
            />
          </div>
        )}
        {f && (
          <div className="mt-1">
            <div className="flex items-center gap-2">
              <TypeIcon mime={f.mime} name={f.name} /> <span className="truncate font-medium">{f.name}</span>{' '}
              <span className="text-sm text-muted">{formatSize(f.size)}</span>
            </div>
            {f.status === 'receiving' && (
              <p className="mt-1 text-xs font-bold text-muted" data-testid="speed">
                {f.paused ? 'Paused' : speed > 0 ? `${formatSize(speed)}/s` : 'Starting…'}
              </p>
            )}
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
              <p className="mt-1 text-sm font-bold">Didn’t arrive. See the message above.</p>
            )}
          </div>
        )}
      </div>
      {item.text !== undefined && (
        <CopyButton
          text={item.text}
          label="Copy"
          icon={<Copy size={20} />}
          className="min-h-11 self-center px-5 text-base font-bold"
        />
      )}
      {item.ask && (
        <div className="flex gap-2 self-center">
          <button
            data-testid="ask-choose"
            onClick={() => pick.current?.click()}
            className="btn tone-lime min-h-11 !py-1.5"
          >
            Choose files to send
          </button>
          <button onClick={() => void dismiss()} className="btn-ghost min-h-11 !py-1.5">
            Not now
          </button>
        </div>
      )}
      {f?.status === 'offered' && (
        <OfferButtons id={item.id} from={item.from} name={person.name} color={person.color} />
      )}
      {f?.status === 'receiving' && (
        <button
          data-testid="pause-receive"
          onClick={() => current.mesh?.receiver.setPaused(item.id, !f.paused)}
          className="btn-ghost !py-1.5"
        >
          {f.paused ? 'Resume' : 'Pause'}
        </button>
      )}
      {f?.status === 'receiving' && (
        <button
          data-testid="cancel-receive"
          onClick={() => current.mesh?.receiver.cancel(item.id)}
          className="btn-ghost !py-1.5"
        >
          Cancel
        </button>
      )}
      {f?.status === 'done' && f.saved && (
        <>
          <span data-testid="saved-to" title={f.saved} className="self-center text-sm font-bold text-muted">
            Saved
          </span>
          <ShowInFolder path={f.saved} />
        </>
      )}
      {f?.status === 'done' && !f.saved && (
        <button
          data-testid="save"
          onClick={save}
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
});
