import { useState } from 'react';
import { Dialog } from 'radix-ui';
import QRCode from 'qrcode';
import { Link2 } from 'lucide-react';
import { current } from './hooks.ts';
import { Scanner } from './Scanner.tsx';

/**
 * "Link my device": show a one-time code on one of your devices and enter or scan it on the other.
 * Both then show as one person called "You". The code travels only over the encrypted device-to-device
 * channel and the merge is saved on each device; the server never sees any of it.
 */
export function LinkDevice({ labelClass }: { labelClass?: string }) {
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<'show' | 'enter'>('show');
  const [code, setCode] = useState('');
  const [src, setSrc] = useState('');
  const [text, setText] = useState('');
  const [scanning, setScanning] = useState(false);
  const [msg, setMsg] = useState('');

  const offer = () => {
    const c = current.mesh?.messages.linkOffer() ?? '';
    setCode(c);
    if (c)
      QRCode.toDataURL(c, {
        width: 480,
        margin: 2,
        color: { dark: '#16133a', light: '#ffffff' },
      }).then(setSrc);
  };

  const submit = (t: string) => {
    if (current.mesh?.messages.linkWith(t)) {
      setOpen(false);
      setText('');
      setMsg('');
    } else
      setMsg(
        'That code is not from a device in this room. Open Link my device on your other device, in this same room.',
      );
  };

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (o && mode === 'show') offer();
      }}
    >
      <Dialog.Trigger asChild>
        <button className="btn btn-quiet" title="Link my device">
          <Link2 size={18} /> <span className={labelClass}>Link my device</span>
        </button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content
          data-testid="link-dialog"
          className="fixed left-1/2 top-1/2 z-50 max-h-[90dvh] w-[min(92vw,26rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]"
        >
          <Dialog.Title className="font-display text-2xl">Link my device</Dialog.Title>
          <Dialog.Description className="mt-1 text-sm text-muted">
            Join this room on your other device, then link the two. They will show as one person,
            “You”. Only your devices know about it.
          </Dialog.Description>
          <div className="mt-3 flex gap-2">
            <button
              aria-pressed={mode === 'show'}
              onClick={() => {
                setMode('show');
                offer();
              }}
              className="btn btn-quiet"
            >
              Show a code
            </button>
            <button
              aria-pressed={mode === 'enter'}
              onClick={() => setMode('enter')}
              className="btn btn-quiet"
            >
              Enter a code
            </button>
          </div>
          {mode === 'show' ? (
            <div className="mt-3 text-center">
              {src && (
                <img
                  src={src}
                  alt="Link code"
                  className="mx-auto w-full rounded-xl border border-edge"
                />
              )}
              <p className="mt-2 text-sm text-muted">
                Scan this on your other device, or type the code.
              </p>
              <code data-testid="link-code" className="mt-1 block break-all text-xs">
                {code}
              </code>
            </div>
          ) : (
            <form
              className="mt-3 flex flex-col gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                submit(text);
              }}
            >
              <label htmlFor="link-input" className="text-sm font-bold">
                Code from your other device
              </label>
              <input
                id="link-input"
                value={text}
                onChange={(e) => setText(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                className="min-h-11 rounded-lg border border-edge bg-bg px-3 text-text outline-none"
              />
              {msg && (
                <p role="alert" className="text-sm font-bold">
                  {msg}
                </p>
              )}
              <button className="btn tone-violet">Link</button>
              <button
                type="button"
                onClick={() => setScanning(!scanning)}
                className="btn btn-quiet"
              >
                {scanning ? 'Stop scanning' : 'Scan with camera'}
              </button>
              {scanning && <Scanner onResult={submit} onError={setMsg} />}
            </form>
          )}
          <Dialog.Close className="btn btn-quiet mt-4">Close</Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
