import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { useTargets } from '../hooks.ts';
import { CoverTool } from './CoverTool.tsx';
import { LinkTool } from './LinkTool.tsx';
import { PrivateCopyTool } from './PrivateCopyTool.tsx';
import { SmallerCopyTool } from './SmallerCopyTool.tsx';

const TABS = [
  ['link', 'Clean a link'],
  ['private', 'Private copy'],
  ['cover', 'Cover or crop'],
  ['smaller', 'Smaller copy'],
] as const;

/** Four small tools that run only on this device before anything is sent. Loaded when first opened. */
export default function PrivacyTools({ onClose }: { onClose: () => void }) {
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('link');
  const keys = useTargets().map((t) => t.key);
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[90vh] w-[min(92vw,30rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]">
          <Dialog.Title className="font-display text-2xl">Privacy tools</Dialog.Title>
          <Dialog.Description className="mt-1 text-sm text-muted">
            These work on this device only. Nothing leaves it until you press send.
          </Dialog.Description>
          <div className="mt-3 flex flex-wrap gap-2" role="tablist">
            {TABS.map(([id, label]) => (
              <button
                key={id}
                role="tab"
                aria-selected={tab === id}
                onClick={() => setTab(id)}
                className={`btn ${tab === id ? 'tone-violet' : 'btn-quiet'}`}
              >
                {label}
              </button>
            ))}
          </div>
          <div className="mt-4" role="tabpanel">
            {tab === 'link' && <LinkTool canSend={keys.length > 0} />}
            {tab === 'private' && <PrivateCopyTool keys={keys} />}
            {tab === 'cover' && <CoverTool keys={keys} />}
            {tab === 'smaller' && <SmallerCopyTool keys={keys} />}
          </div>
          <Dialog.Close className="btn btn-quiet mt-5">Done</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
