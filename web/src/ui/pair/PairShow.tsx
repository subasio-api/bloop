import { useEffect, useState } from 'react';
import { Copy } from 'lucide-react';
import { CopyButton } from '../CopyButton.tsx';

/** The code (or QR code) this device shows, until the other device enters it. */
export function PairShow({
  state,
  onSwitch,
  onCancel,
}: {
  state: { code?: string; qr?: string };
  onSwitch: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="flex flex-col gap-4">
      {state.code ? (
        <>
          <p className="text-muted">On the other device, open Add a person and enter this code:</p>
          <p
            data-testid="pair-code"
            className="rounded-xl border border-line bg-bg px-5 py-4 text-center font-display text-4xl"
          >
            {state.code}
          </p>
        </>
      ) : (
        state.qr && <QrPanel payload={state.qr} />
      )}
      <p role="status" className="text-sm text-muted">
        Waiting for the other device… Keep this screen open.
      </p>
      <div className="flex flex-wrap gap-3">
        <button className="btn btn-quiet" onClick={onSwitch}>
          {state.code ? 'Show a QR code instead' : 'Show a typed code instead'}
        </button>
        <button className="btn btn-quiet" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </div>
  );
}

function QrPanel({ payload }: { payload: string }) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    // Dark on white in both themes: scanners need the contrast.
    void import('qrcode').then(({ default: QRCode }) =>
      QRCode.toDataURL(payload, { width: 480, margin: 2, color: { dark: '#16133a', light: '#ffffff' } }).then(
        setSrc,
      ),
    );
  }, [payload]);
  return (
    <>
      <p className="text-muted">On the other device, open Add a person and scan this code.</p>
      {src && <img src={src} alt="Pairing QR code" className="mx-auto w-full max-w-xs rounded-xl border border-edge" />}
      <details className="text-sm">
        <summary className="cursor-pointer text-muted">Can’t scan? Paste it instead</summary>
        <p className="mt-2 text-muted">
          Send this text only to the person you are pairing with, then paste it into their code box.
        </p>
        <textarea
          readOnly
          aria-label="QR code text"
          value={payload}
          rows={3}
          className="mt-2 w-full break-all rounded-xl border border-line bg-bg p-3 font-mono text-xs text-text"
        />
        <CopyButton text={payload} label="Copy" icon={<Copy size={16} />} />
      </details>
    </>
  );
}
