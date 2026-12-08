import { ShieldCheck } from 'lucide-react';
import { markVerified, useBloop, type PeerView } from '../store.ts';
import { SafetyCode } from './Fruit.tsx';
import { current } from './hooks.ts';

/** Four fruits + a number to compare, with Verify / key-changed actions. Shared by the lock panel and the person popup. */
export function SecurityBody({
  view,
  name,
  onDone,
}: {
  view: PeerView;
  name: string;
  onDone?: () => void;
}) {
  const verified = useBloop((s) => s.verified);
  const changed = useBloop((s) => (view.device ? s.keyChanged[view.device.key] : undefined));
  const key = view.device?.key;
  const isVerified = !!key && verified.includes(key);
  if (!view.code) return null;
  return (
    <>
      <p className="mt-3 text-sm font-bold">Do these four fruits match on {name}’s screen?</p>
      <div className="mt-2">
        <SafetyCode code={view.code} size={36} />
      </div>
      {view.number && (
        <p className="mt-2 text-sm text-muted">
          Or read the number:{' '}
          <span data-testid="safety-number" className="font-mono font-bold tracking-widest text-text">
            {view.number}
          </span>
        </p>
      )}
      {changed ? (
        <div data-testid="key-changed" className="mt-3 rounded-xl border-2 border-edge p-3 text-sm">
          <p className="font-bold">This device’s key changed since you verified it.</p>
          <p className="text-muted">
            bloop is not sending anything to it. If the fruits and number match on its screen, you can trust the new key.
          </p>
          <button
            className="btn tone-lime mt-2"
            onClick={() => {
              if (key && view.device) current.mesh?.trust(key, view.device.name);
              onDone?.();
            }}
          >
            They match, trust it
          </button>
        </div>
      ) : isVerified ? (
        <p className="mt-3 flex items-center gap-2 text-sm font-extrabold">
          <ShieldCheck size={16} /> Verified
        </p>
      ) : (
        <div className="mt-3 flex flex-wrap gap-2">
          <button
            className="btn tone-lime"
            onClick={() => {
              if (key && view.device) markVerified(key, view.device.name);
              onDone?.();
            }}
          >
            They match
          </button>
          <button
            className="btn btn-quiet"
            onClick={() => {
              onDone?.();
              if (key) current.mesh?.door.reject(key);
            }}
          >
            They don’t match
          </button>
        </div>
      )}
    </>
  );
}
