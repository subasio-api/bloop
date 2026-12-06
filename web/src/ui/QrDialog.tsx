import { useEffect, useState } from 'react';
import { Dialog } from 'radix-ui';
import QRCode from 'qrcode';
import { Blob } from './bits.tsx';

export function QrDialog({ link, children }: { link: string; children: React.ReactNode }) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    // QR codes stay dark-on-white in both themes: scanners need the contrast.
    QRCode.toDataURL(link, {
      width: 480,
      margin: 2,
      color: { dark: '#16133a', light: '#ffffff' },
    }).then(setSrc);
  }, [link]);
  return (
    <Dialog.Root>
      <Dialog.Trigger asChild>{children}</Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 w-[min(90vw,26rem)] -translate-x-1/2 -translate-y-1/2 rounded-[2rem] border-[3px] border-edge bg-card p-6 text-center text-text shadow-[var(--elev-lg)]">
          <div className="flex items-center justify-center gap-3">
            <Blob color="var(--c-pink)" size={44} seed={1} />
            <Dialog.Title className="font-display text-3xl">Scan to join</Dialog.Title>
          </div>
          <Dialog.Description className="mt-1 text-sm text-muted">
            Point the other device’s camera at this code.
          </Dialog.Description>
          {src && (
            <img
              src={src}
              alt="QR code for this room"
              className="mx-auto mt-4 w-full rounded-2xl border-[3px] border-edge"
            />
          )}
          <Dialog.Close className="btn tone-violet mt-5">Done</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
