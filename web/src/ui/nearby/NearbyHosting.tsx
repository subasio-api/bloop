import { useEffect, useState } from 'react';
import type { LinkView } from '../../platform/nearby.ts';

/** The host's join code as a QR code, until the other device has joined and paired. */
export function NearbyHosting({ view, onEnd }: { view: LinkView; onEnd: () => void }) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    if (!view.code) return;
    // Dark on white in both themes: scanners need the contrast.
    void import('qrcode').then(({ default: QRCode }) =>
      QRCode.toDataURL(view.code!, { width: 480, margin: 2, color: { dark: '#16133a', light: '#ffffff' } }).then(setSrc),
    );
  }, [view.code]);
  return (
    <div className="flex flex-col gap-4">
      <p className="text-muted">
        On the other device, open Nearby in the bloop app and scan this code. It holds this network’s
        password, so only show it to the person you’re sending with.
      </p>
      {src && <img src={src} alt="Nearby join code" className="mx-auto w-full max-w-xs rounded-xl border border-edge" />}
      <p className="text-sm text-muted">
        Network <span className="font-bold text-text">{view.ssid}</span>
      </p>
      <p role="status" className="text-sm text-muted">
        Waiting for the other device… Keep this screen open.
      </p>
      <button className="btn btn-quiet self-start" onClick={onEnd}>
        Stop Nearby
      </button>
    </div>
  );
}
