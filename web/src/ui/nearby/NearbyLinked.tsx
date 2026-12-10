import { useEffect, useState } from 'react';
import { Check, Paperclip, ShieldCheck } from 'lucide-react';
import { nativeTransfers, type NativeEvent } from '../../platform/nativeTransfer.ts';
import { pickNativeFiles } from '../../platform/nativeFiles.ts';
import type { NearbyLink } from '../../platform/nearby.ts';
import { formatSize } from '../bits.tsx';
import type { NearbyState } from './state.ts';

const STATE: Record<NativeEvent['state'], string> = {
  waiting: 'Waiting for them to accept',
  active: 'Sending',
  done: 'Done',
  failed: 'Failed',
  withdrawn: 'Taken back',
  paused: 'Paused',
  cancelled: 'Cancelled',
};

/** Linked over Nearby: compare the number, send files, accept theirs, and end when done. */
export function NearbyLinked({
  state,
  link,
  onAccepted,
  onEnd,
}: {
  state: NearbyState;
  link: NearbyLink;
  onAccepted: (ticket: string, id: string) => void;
  onEnd: () => void;
}) {
  const [transfers, setTransfers] = useState<Record<string, NativeEvent>>({});
  const [error, setError] = useState<string>();
  useEffect(() => {
    let stop = () => {};
    let live = true;
    void nativeTransfers()
      ?.listen((e) => setTransfers((all) => ({ ...all, [e.id]: e })))
      .then((s) => (live ? (stop = s) : s()));
    return () => {
      live = false;
      stop();
    };
  }, []);

  const send = async () => {
    setError(undefined);
    const picked = await pickNativeFiles();
    if (!picked?.length) return;
    try {
      const offer = await link.offer(picked.map((p) => p.path));
      setTransfers((all) => ({ ...all, [offer.id]: all[offer.id] ?? waiting(offer.id, offer.bytes) }));
    } catch (e) {
      setError(String(e));
    }
  };
  const accept = (ticket: string) =>
    link.accept(ticket).then((id) => onAccepted(ticket, id), (e: unknown) => setError(String(e)));

  return (
    <div className="flex flex-col gap-4">
      <p className="flex items-center gap-2 font-bold">
        <ShieldCheck size={20} aria-hidden /> Linked. Check both screens show
        <span data-testid="nearby-safety" className="font-display text-2xl tracking-widest">
          {state.view.safety}
        </span>
      </p>
      <button className="btn tone-violet self-start" onClick={() => void send()}>
        <Paperclip size={18} /> Send files
      </button>
      {error && (
        <p role="alert" className="rounded-xl bg-coral/20 px-3 py-2 font-bold">
          {error}
        </p>
      )}
      {state.offers.map((o) => (
        <div key={o.ticket} className="flex flex-wrap items-center gap-3 rounded-xl border border-line p-3">
          <span>
            {o.files} {o.files === 1 ? 'file' : 'files'}, {formatSize(o.bytes)}
          </span>
          {o.id ? (
            <Progress e={transfers[o.id]} />
          ) : (
            <button className="btn tone-cyan" onClick={() => void accept(o.ticket)}>
              <Check size={18} /> Accept
            </button>
          )}
        </div>
      ))}
      {Object.values(transfers)
        .filter((t) => t.direction === 'send')
        .map((t) => (
          <p key={t.id} className="text-sm text-muted">
            Sending {formatSize(t.total)}: <Progress e={t} />
          </p>
        ))}
      <button className="btn btn-quiet self-start" onClick={onEnd}>
        {state.view.role === 'joined' && state.view.previous ? `End and go back to ${state.view.previous}` : 'End Nearby'}
      </button>
    </div>
  );
}

function Progress({ e }: { e?: NativeEvent }) {
  if (!e) return <span className="text-sm text-muted">Starting…</span>;
  const pct = e.total ? Math.floor((e.done / e.total) * 100) : 0;
  const text = e.state === 'active' ? `${pct}%` : STATE[e.state];
  return <span className="text-sm text-muted">{e.error ? `${text}: ${e.error}` : text}</span>;
}

const waiting = (id: string, total: number): NativeEvent => ({
  id,
  direction: 'send',
  state: 'waiting',
  done: 0,
  total,
  files: 0,
  error: null,
  saved: [],
});
