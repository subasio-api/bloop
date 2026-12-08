import { useState } from 'react';
import { Play, RefreshCw } from 'lucide-react';
import { UPDATE_TEXT, checkNow, type UpdateState } from '../../lib/updates.ts';
import { InstallButton } from '../InstallButton.tsx';
import { UpdateRow } from '../Update.tsx';
import { Section } from './parts.tsx';

const PROMISES = [
  'Free: no accounts, no ads, no paid tiers, no tracking.',
  'End-to-end encrypted: only the devices involved can read files, file names, text and chat.',
  'bloop’s server only introduces devices and passes along data it can’t read. It stores no files, messages or contacts.',
  'Choose files, choose who, send.',
];

export function About({ onIntro }: { onIntro: () => void }) {
  const [update, setUpdate] = useState<UpdateState | 'checking'>();
  return (
    <Section title="About">
      <p className="text-[13px] font-medium">bloop version {__APP_VERSION__}</p>
      <ul className="list-disc pl-5 text-[13px]">
        {PROMISES.map((p) => (
          <li key={p}>{p}</li>
        ))}
      </ul>
      <h3 className="mt-2 text-[13px] font-bold">What Cloudflare can see</h3>
      <p className="text-[13px]">
        Cloudflare runs bloop’s server. It can see that devices connected, when, from which internet
        address, and roughly how much data moved. It can’t see what: not your files, names, messages
        or the words in your room code.
      </p>
      <details className="text-[13px]">
        <summary className="flex min-h-11 cursor-pointer items-center font-bold">Licence</summary>
        <p className="text-muted">
          MIT License. Copyright (c) 2026 Bloop contributors. You may use, copy, change and share
          bloop, keeping this notice. It comes with no warranty. Built with open-source software.
        </p>
      </details>
      <button
        className="btn btn-quiet self-start"
        // Safari doesn't focus a clicked button: do it, so closing the introduction comes back here.
        onClick={(e) => {
          e.currentTarget.focus();
          onIntro();
        }}
      >
        <Play size={16} /> Show the introduction
      </button>
      <InstallButton className="items-start" />
      <UpdateRow />
      <button
        className="btn btn-quiet self-start"
        disabled={update === 'checking'}
        onClick={() => {
          setUpdate('checking');
          void checkNow().then(setUpdate);
        }}
      >
        <RefreshCw size={16} /> Check for updates
      </button>
      <p role="status" className="text-[13px] text-muted">
        {update === 'checking' ? 'Checking…' : update && UPDATE_TEXT[update]}
      </p>
    </Section>
  );
}
