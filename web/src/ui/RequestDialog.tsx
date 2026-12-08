import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { X } from 'lucide-react';
import type { Card } from '../lib/people.ts';
import { current } from './hooks.ts';

/** "Request a file": a short note to a person (all their devices). They choose what to send; nothing is browsable. */
export function RequestDialog({
  card,
  open,
  onOpenChange,
}: {
  card: Card;
  open: boolean;
  onOpenChange: (o: boolean) => void;
}) {
  const [note, setNote] = useState('');
  const send = () => {
    current.mesh?.messages.requestFile(
      card.devices.map((d) => d.key),
      note,
    );
    setNote('');
    onOpenChange(false);
  };
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content
          data-testid="request-dialog"
          className="fixed left-1/2 top-1/2 z-50 w-[min(92vw,26rem)] -translate-x-1/2 -translate-y-1/2 rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]"
        >
          <div className="flex items-start gap-2">
            <Dialog.Title className="min-w-0 flex-1 font-display text-2xl">
              Request a file from {card.name}
            </Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="grid size-11 shrink-0 place-items-center rounded-lg text-muted hover:text-text"
            >
              <X size={18} />
            </Dialog.Close>
          </div>
          <Dialog.Description className="text-sm text-muted">
            They choose what to send. This gives you no access to their files.
          </Dialog.Description>
          <label className="mt-3 block text-sm font-bold">
            Short note (optional)
            <input
              value={note}
              maxLength={200}
              onChange={(e) => setNote(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && send()}
              placeholder="The lab report, please"
              className="mt-1 min-h-11 w-full rounded-lg border border-edge bg-bg px-3 text-base font-normal"
            />
          </label>
          <button data-testid="request-send" onClick={send} className="btn tone-lime mt-4 min-h-11">
            Request a file
          </button>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
