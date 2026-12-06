import { useEffect, useState } from 'react';
import { Dialog } from 'radix-ui';
import QRCode from 'qrcode';

export function QrDialog({ link, children }: { link: string; children: React.ReactNode }) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    QRCode.toDataURL(link, { width: 480, margin: 1, color: { dark: '#0b0d1a', light: '#ffffff' } }).then(setSrc);
  }, [link]);
  return (
    <Dialog.Root>
      <Dialog.Trigger asChild>{children}</Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 bg-black/70" />
        <Dialog.Content className="fixed left-1/2 top-1/2 w-[min(90vw,26rem)] -translate-x-1/2 -translate-y-1/2 rounded-3xl bg-panel p-6 text-center">
          <Dialog.Title className="font-display text-2xl font-bold">Scan to join</Dialog.Title>
          <Dialog.Description className="mt-1 text-sm text-muted">Point the other device’s camera at this code.</Dialog.Description>
          {src && <img src={src} alt="QR code for this room" className="mx-auto mt-4 w-full rounded-2xl" />}
          <Dialog.Close className="mt-4 rounded-xl border border-line px-4 py-2">Done</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
