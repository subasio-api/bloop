import { useState } from 'react';
import { BadgeCheck, Trash2 } from 'lucide-react';
import { patch, useBloop } from '../../store.ts';
import { clearHistory } from '../../lib/history.ts';
import { Section, Toggle } from './parts.tsx';

export function Privacy() {
  const { verified, verifiedNames, renames, askFirst, autoAcceptVerified, privateMode } =
    useBloop();
  const [clearing, setClearing] = useState<'ask' | 'done'>();
  return (
    <Section title="Privacy & security">
      <Toggle
        label="Private mode"
        about="Hide your internet address from everyone, even people you trust. Slower. Not applied to transfers yet: it starts working with the new connection path."
        checked={privateMode}
        onChange={(on) => patch({ privateMode: on })}
      />
      <Toggle
        label="Ask me before receiving files"
        about="You see names and sizes, then accept or decline. Your own linked devices, and people you always accept from, skip this."
        checked={askFirst}
        onChange={(on) => patch({ askFirst: on })}
      />
      <Toggle
        label="Accept automatically from my verified devices"
        about="No need to ask for devices you have checked."
        checked={autoAcceptVerified}
        disabled={!askFirst}
        onChange={(on) => patch({ autoAcceptVerified: on })}
      />
      <h3 className="mt-2 text-[13px] font-bold">Verified devices</h3>
      {verified.length === 0 ? (
        <p className="text-[13px] text-muted">
          None yet. Tap the lock on someone’s desk to compare safety codes.
        </p>
      ) : (
        <ul className="flex flex-col">
          {verified.map((key) => {
            const name = renames[key] ?? verifiedNames[key] ?? 'Unnamed device';
            return (
              <li key={key} className="flex min-h-11 items-center gap-2 text-[13px] font-medium">
                <BadgeCheck size={16} aria-hidden className="shrink-0" />
                <span className="min-w-0 flex-1 truncate">
                  {name} <span className="font-normal text-muted">· {key.slice(0, 6)}</span>
                </span>
                <button
                  className="btn btn-quiet"
                  aria-label={`Remove ${name} from verified devices`}
                  onClick={() => patch({ verified: verified.filter((k) => k !== key) })}
                >
                  Remove
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <p className="mt-2 text-[13px] text-muted">
        Clear history removes the Files list, the chat, the list of what you sent and received, and received files you
        haven’t saved.
      </p>
      {clearing === 'ask' ? (
        <div className="flex flex-wrap gap-2">
          <button
            className="btn btn-quiet border-coral"
            onClick={() => void clearHistory().then(() => setClearing('done'))}
          >
            <Trash2 size={16} /> Yes, clear it
          </button>
          <button className="btn btn-quiet" onClick={() => setClearing(undefined)}>
            Keep it
          </button>
        </div>
      ) : (
        <button className="btn btn-quiet self-start" onClick={() => setClearing('ask')}>
          <Trash2 size={16} /> Clear history
        </button>
      )}
      <p role="status" className="text-[13px] text-muted">
        {clearing === 'done' && 'History cleared.'}
      </p>
    </Section>
  );
}
