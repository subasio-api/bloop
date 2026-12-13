import { useEffect, useRef, useState } from 'react';
import { contactSheet } from '../../preview/sheet.ts';
import { holdBack } from '../../transfer/outgoing.ts';
import { renamed } from '../../privacy/flatten.ts';
import { formatSize } from '../bits.tsx';
import { sendFilesTo } from '../send.ts';

interface Made {
  files: File[];
  sheet: File;
  url: string;
}

/**
 * Choose photos and videos; one contact sheet goes first and each original is offered after it, to be
 * taken only if the other person says yes. The originals on this device are never changed.
 */
export function PreviewTool({ keys }: { keys: string[] }) {
  const [made, setMade] = useState<Made>();
  const [state, setState] = useState<'idle' | 'working' | 'failed'>('idle');
  const url = useRef<string | undefined>(undefined);
  const run = useRef(0);

  useEffect(() => () => void (url.current && URL.revokeObjectURL(url.current)), []);

  const choose = async (picked: File[]) => {
    const mine = ++run.current;
    if (url.current) URL.revokeObjectURL(url.current);
    url.current = undefined;
    setMade(undefined);
    if (!picked.length) return setState('idle');
    setState('working');
    const blob = await contactSheet(picked);
    if (run.current !== mine) return;
    if (!blob) return setState('failed');
    const sheet = new File([blob], renamed(picked.length === 1 ? picked[0]!.name : 'photos', 'previews', '.jpg'), {
      type: 'image/jpeg',
    });
    url.current = URL.createObjectURL(blob);
    setMade({ files: picked, sheet, url: url.current });
    setState('idle');
  };

  const send = () => {
    if (!made) return;
    // The sheet first, then every original, each one only on request.
    sendFilesTo([made.sheet, ...made.files.map((f) => holdBack(f))], keys);
  };
  const total = made?.files.reduce((n, f) => n + f.size, 0) ?? 0;

  return (
    <div className="space-y-3">
      <label className="block text-sm font-bold text-muted" htmlFor="preview-files">
        Choose photos or videos
      </label>
      <input
        id="preview-files"
        data-testid="preview-input"
        type="file"
        multiple
        accept="image/*,video/*"
        onChange={(e) => void choose([...(e.target.files ?? [])])}
      />
      {state === 'working' && <p role="status" className="text-sm">Making the contact sheet…</p>}
      {state === 'failed' && <p role="status" className="text-sm">Could not make a contact sheet from that.</p>}
      {made && (
        <div data-testid="preview-report" className="text-sm">
          <img src={made.url} alt="Contact sheet" className="max-h-60 w-full rounded-lg border border-edge object-contain" />
          <p className="mt-2">
            They get this one picture ({formatSize(made.sheet.size)}) first. The {made.files.length} original
            {made.files.length > 1 ? 's' : ''} ({formatSize(total)}) wait until they say yes to each.
          </p>
        </div>
      )}
      <button
        className="btn tone-pink"
        disabled={!made || !keys.length}
        title={keys.length ? 'Send the contact sheet, then offer the originals' : 'Pick someone first'}
        onClick={send}
      >
        Send previews first
      </button>
    </div>
  );
}
