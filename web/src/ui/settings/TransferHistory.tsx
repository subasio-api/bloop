import { useState } from 'react';
import { Trash2 } from 'lucide-react';
import { clearTransferHistory, useHistory } from '../../lib/transferHistory.ts';
import { patch, useBloop } from '../../store.ts';
import { formatSize } from '../bits.tsx';
import { Section, Toggle } from './parts.tsx';

/** What was sent and received, kept on this device until cleared. */
export function TransferHistory() {
  const keep = useBloop((s) => s.keepHistory);
  const items = useHistory((s) => s.items);
  const [all, setAll] = useState(false);
  const shown = all ? items : items.slice(0, 8);
  return (
    <Section title="Sent and received">
      <Toggle
        label="Keep a list of what I send and receive"
        about="File names, sizes and who, kept on this device only (never the files). Turn off to stop adding to it."
        checked={keep}
        onChange={(on) => patch({ keepHistory: on })}
      />
      {items.length === 0 ? (
        <p className="text-[13px] text-muted" data-testid="history-empty">
          Nothing here yet.
        </p>
      ) : (
        <ul data-testid="history-list" className="max-h-64 overflow-y-auto text-[13px]">
          {shown.map((h) => (
            <li key={h.id} className="flex min-h-9 items-center gap-2 border-b border-line/50 py-1">
              <span aria-hidden>{h.dir === 'in' ? '↓' : '↑'}</span>
              <span className="min-w-0 flex-1 truncate">
                {h.name} <span className="text-muted">· {formatSize(h.size)}</span>
              </span>
              <span className="shrink-0 text-muted">
                {h.dir === 'in' ? 'from' : 'to'} {h.who}
              </span>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-2">
        {items.length > 8 && (
          <button className="btn btn-quiet" onClick={() => setAll(!all)}>
            {all ? 'Show fewer' : `Show all ${items.length}`}
          </button>
        )}
        <button
          className="btn btn-quiet"
          disabled={!items.length}
          onClick={() => void clearTransferHistory()}
        >
          <Trash2 size={16} /> Clear this list
        </button>
      </div>
    </Section>
  );
}
