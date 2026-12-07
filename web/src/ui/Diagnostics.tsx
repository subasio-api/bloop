import { useEffect, useState } from 'react';
import { Check, Minus, RefreshCw, X } from 'lucide-react';
import { useBloop } from '../store.ts';
import { STUN_ONLY, rows, runTest, type Row } from '../lib/diagnostics.ts';
import { ROUTE_LABEL } from '../lib/route.ts';
import { personName } from '../lib/people.ts';
import { current } from './hooks.ts';
import { CopyButton } from './CopyButton.tsx';
import { SelfTest } from './SelfTest.tsx';

const ICONS = { works: Check, blocked: X, 'not tested': Minus };

/** In a room, test the same servers the room uses (relays included); otherwise just the public helper. */
function servers(): Promise<RTCIceServer[]> {
  const mesh = current.mesh;
  if (!mesh) return Promise.resolve(STUN_ONLY);
  return Promise.race([
    mesh.iceServers,
    new Promise<RTCIceServer[]>((resolve) => setTimeout(() => resolve(STUN_ONLY), 3000)),
  ]);
}

export function Diagnostics() {
  const [result, setResult] = useState<Row[]>();
  const [run, setRun] = useState(0);
  const { peers, renames, status } = useBloop();
  useEffect(() => {
    let stale = false;
    void servers()
      .then(runTest)
      .then((f) => !stale && setResult(rows(f)));
    return () => {
      stale = true;
    };
  }, [run]);
  const again = () => {
    setResult(undefined);
    setRun((n) => n + 1);
  };
  const connected = Object.values(peers).filter((p) => p.device && !p.held && p.via);
  return (
    <div className="flex flex-col gap-3 py-4 text-[13px]">
      <SelfTest />
      <h3 className="font-bold">What your network allows</h3>
      <p className="text-muted">
        This runs on your device and reports to nobody. To test the internet paths it asks the
        connection helper which routes your network allows.
      </p>
      <p role="status" className="font-bold">
        {result ? 'Test finished.' : 'Testing… this takes a few seconds.'}
      </p>
      {result && (
        <ul className="flex flex-col gap-2">
          {result.map((r) => {
            const Icon = ICONS[r.status];
            return (
              <li
                key={r.id}
                data-testid={`test-${r.id}`}
                className="flex items-start gap-3 rounded-xl border border-line p-3"
              >
                <Icon size={18} aria-hidden className="mt-0.5 shrink-0" />
                <span className="min-w-0">
                  <span className="font-bold">
                    {r.label}: {r.status}
                  </span>
                  <span className="block text-muted">{r.note}</span>
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <h3 className="font-bold">Route in use</h3>
      {connected.length ? (
        <ul data-testid="test-routes">
          {connected.map((p) => (
            <li key={p.id}>
              {personName(p.device!, renames)}: {ROUTE_LABEL[p.via!]}
            </li>
          ))}
        </ul>
      ) : (
        <p data-testid="test-routes" className="text-muted">
          {status === 'open'
            ? 'No other device is connected right now.'
            : 'Open a room and connect a device to see which route it takes.'}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button className="btn btn-quiet" disabled={!result} onClick={again}>
          <RefreshCw size={16} /> Test again
        </button>
        {current.mesh && (
          <CopyButton text={() => current.mesh?.report() ?? ''} label="Copy debug info" />
        )}
      </div>
    </div>
  );
}
