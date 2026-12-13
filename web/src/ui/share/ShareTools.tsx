import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { useTargets } from '../hooks.ts';
import { HandoffTool } from './HandoffTool.tsx';
import { PreviewTool } from './PreviewTool.tsx';

const TABS = [
  ['previews', 'Previews first'],
  ['handoff', 'Pack a handoff'],
] as const;

/** Two ways to send a lot at once: a contact sheet before the originals, or a folder with a "start here" note. */
export default function ShareTools({ onClose }: { onClose: () => void }) {
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('previews');
  const keys = useTargets().map((t) => t.key);
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[90vh] w-[min(92vw,30rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]">
          <Dialog.Title className="font-display text-2xl">Send a lot at once</Dialog.Title>
          <Dialog.Description className="mt-1 text-sm text-muted">
            Everything is still end to end encrypted. Nothing leaves this device until you press send.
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
            {tab === 'previews' && <PreviewTool keys={keys} />}
            {tab === 'handoff' && <HandoffTool keys={keys} />}
          </div>
          <Dialog.Close className="btn btn-quiet mt-5">Done</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
