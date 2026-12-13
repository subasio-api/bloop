import { useState } from 'react';
import { privateCopy, type PrivateCopy } from '../../privacy/stripMeta.ts';
import { renamed } from '../../privacy/flatten.ts';
import { sendFilesTo } from '../send.ts';

interface Picked {
  name: string;
  type: string;
  result?: PrivateCopy;
}

/** Choose a photo, see what is hidden in it, and send a copy without it. The original is never changed. */
export function PrivateCopyTool({ keys }: { keys: string[] }) {
  const [picked, setPicked] = useState<Picked>();
  const [copy, setCopy] = useState<File>();

  const choose = async (file: File | undefined) => {
    setCopy(undefined);
    if (!file) return setPicked(undefined);
    const result = privateCopy(new Uint8Array(await file.arrayBuffer()));
    setPicked({ name: file.name, type: file.type, result });
    if (result) {
      setCopy(new File([result.bytes as BlobPart], renamed(file.name, 'private'), { type: file.type }));
    }
  };

  return (
    <div className="space-y-3">
      <label className="block text-sm font-bold text-muted" htmlFor="private-file">
        Choose a photo (JPEG or PNG)
      </label>
      <input
        id="private-file"
        data-testid="private-input"
        type="file"
        accept="image/jpeg,image/png"
        onChange={(e) => void choose(e.target.files?.[0])}
      />
      {picked && !picked.result && (
        <p data-testid="private-unsupported" role="status" className="text-sm">
          I can only clean JPEG and PNG photos. {picked.name} stays as it is; HEIC and other kinds can’t be cleaned
          here yet.
        </p>
      )}
      {picked?.result && (
        <div data-testid="private-report" className="text-sm">
          {picked.result.removed.length ? (
            <>
              <p className="font-bold">
                Taken out{picked.result.gps ? ' (it showed where it was taken)' : ''}:
              </p>
              <ul className="list-disc pl-5">
                {picked.result.removed.map((r) => (
                  <li key={r}>{r}</li>
                ))}
              </ul>
            </>
          ) : (
            <p>Nothing hidden in this photo. The copy is the same.</p>
          )}
          <p className="mt-1 text-muted">The original on this device is not changed.</p>
        </div>
      )}
      <button
        className="btn tone-pink"
        disabled={!copy || !keys.length}
        title={keys.length ? 'Send the private copy' : 'Pick someone first'}
        onClick={() => copy && sendFilesTo([copy], keys)}
      >
        Send private copy
      </button>
    </div>
  );
}
