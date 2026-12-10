import { useState } from 'react';
import { ShieldAlert, ShieldCheck } from 'lucide-react';
import { bytesToHex } from '@noble/hashes/utils.js';
import { saveContact } from '../../lib/contacts.ts';
import { cleanName, colorFor } from '../../lib/people.ts';
import { showSafetyNumber } from '../../lib/pairing/safety.ts';
import type { PairState } from '../../lib/pairing/session.ts';

type Paired = Extract<PairState, { step: 'paired' }>;

/** Both screens show the safety number; the person checks they match, names the contact and saves. */
export function PairDone({ state, onDone }: { state: Paired; onDone: (saved: boolean) => void }) {
  // Their name usually arrives a moment after pairing: it fills the box unless the person typed one.
  const [typed, setTyped] = useState<string>();
  const name = typed ?? state.name ?? '';
  const [different, setDifferent] = useState(false);

  if (different)
    return (
      <div className="flex flex-col gap-4">
        <p role="alert" className="flex gap-2 rounded-xl bg-coral/20 px-3 py-2 font-bold">
          <ShieldAlert size={20} className="shrink-0" aria-hidden />
          Nothing was saved. Different numbers can mean someone got in between. Start again, ideally
          side by side.
        </p>
        <button className="btn tone-violet" onClick={() => onDone(false)}>
          Start again
        </button>
      </div>
    );

  const save = async () => {
    const key = bytesToHex(state.peer);
    await saveContact({
      key,
      name: cleanName(name) ?? 'Someone',
      pairSecret: state.pairSecret,
      verified: true,
      added: Date.now(),
      source: 'paired',
      color: colorFor(key),
    });
    onDone(true);
  };

  return (
    <div className="flex flex-col gap-4">
      <p className="flex items-center gap-2 font-bold">
        <ShieldCheck size={20} aria-hidden /> Paired{state.name ? ` with ${state.name}` : ''}
      </p>
      <p className="text-muted">Check that both screens show the same number:</p>
      <p
        data-testid="safety-number"
        aria-label={`Safety number ${state.safety.split('').join(' ')}`}
        className="rounded-xl border border-line bg-bg px-5 py-4 text-center font-display text-5xl tracking-widest tabular-nums"
      >
        {showSafetyNumber(state.safety)}
      </p>
      <label htmlFor="contact-name" className="text-sm font-extrabold uppercase tracking-widest text-muted">
        Save as
      </label>
      <input
        id="contact-name"
        value={name}
        maxLength={40}
        onChange={(e) => setTyped(e.target.value)}
        placeholder="Their name"
        className="rounded-xl border border-line bg-bg px-4 py-3 text-lg text-text outline-none placeholder:text-muted focus:border-violet"
      />
      <div className="flex flex-wrap gap-3">
        <button className="btn tone-violet" disabled={!cleanName(name)} onClick={() => void save()}>
          Numbers match, save
        </button>
        <button className="btn btn-quiet" onClick={() => setDifferent(true)}>
          They’re different
        </button>
      </div>
    </div>
  );
}
