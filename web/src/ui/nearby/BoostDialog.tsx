import { lazy, Suspense } from 'react';
import { Dialog } from 'radix-ui';

// Loaded on first open, so the room doesn't carry it.
const BoostPanel = lazy(() => import('./Boost.tsx').then((m) => ({ default: m.BoostPanel })));

/** Boost over the room ("Boost speed" on a slow connection), so the room and its files keep going. */
export function BoostDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content
          data-testid="boost-dialog"
          className="fixed left-1/2 top-1/2 z-50 max-h-[90dvh] w-[min(92vw,30rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]"
        >
          <Dialog.Title className="font-display text-2xl">Boost speed</Dialog.Title>
          <Dialog.Description className="mb-4 mt-1 text-sm text-muted">
            Link a phone straight to a computer over the computer’s own Wi-Fi.
          </Dialog.Description>
          <Suspense fallback={<p className="text-muted">Loading…</p>}>
            <BoostPanel />
          </Suspense>
          <Dialog.Close className="btn btn-quiet mt-4">Close</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
