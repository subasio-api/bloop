import { useEffect, useRef } from 'react';

/** Camera preview that calls onResult with the text of each QR code it reads. */
export function Scanner({
  onResult,
  onError,
}: {
  onResult: (text: string) => void;
  onError: (e: string) => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const cb = useRef({ onResult, onError });
  useEffect(() => {
    cb.current = { onResult, onError };
  });
  useEffect(() => {
    let stop = () => {};
    import('qr-scanner').then(({ default: QrScanner }) => {
      const s = new QrScanner(video.current!, (r) => cb.current.onResult(r.data), {
        returnDetailedScanResult: true,
      });
      s.start().catch(() => cb.current.onError('Camera not available. Type the code instead.'));
      stop = () => s.destroy();
    });
    return () => stop();
  }, []);
  return (
    <video
      ref={video}
      className="aspect-square w-full rounded-3xl border-[3px] border-edge bg-card object-cover"
      muted
      playsInline
    />
  );
}
