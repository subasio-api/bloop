import { useEffect, useState } from 'react';
import { Clock, X } from 'lucide-react';
import { loadOutbox, outbox } from '../../transfer/outboxStore.ts';
import type { Parcel } from '../../transfer/outbox.ts';
import { useSavedPeople } from '../people/useSaved.ts';
import { formatSize } from '../bits.tsx';

/** Files on this device waiting for someone who isn't here yet, with a way to cancel each. */
function useWaiting(): Parcel[] {
  const [all, setAll] = useState<Parcel[]>([]);
  useEffect(() => {
    let live = true;
    const read = () => live && setAll(outbox.people().flatMap((k) => outbox.for(k)));
    void loadOutbox().then(read);
    const off = outbox.onChange(read);
    return () => {
      live = false;
      off();
    };
  }, []);
  return all;
}

export function Waiting() {
  const parcels = useWaiting();
  const people = useSavedPeople() ?? [];
  if (!parcels.length) return null;
  const nameOf = (key: string) => people.find((c) => c.key === key)?.name ?? 'Someone';
  return (
    <section
      data-testid="waiting"
      aria-label="Waiting to be sent"
      className="rounded-xl border border-edge bg-card p-3 text-sm text-text"
    >
      <h2 className="mb-1 flex items-center gap-1.5 font-bold text-muted">
        <Clock size={14} aria-hidden /> Waiting for them to join
      </h2>
      <ul className="flex flex-col gap-1">
        {parcels.map((p) => (
          <li key={p.id} data-testid="parcel" data-name={p.name} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate">
              {p.name} <span className="text-muted">for {nameOf(p.to)} · {formatSize(p.size)}</span>
            </span>
            <button
              type="button"
              aria-label={`Cancel ${p.name}`}
              onClick={() => void outbox.remove(p.id)}
              className="btn btn-quiet min-h-11 min-w-11"
            >
              <X size={16} aria-hidden />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
