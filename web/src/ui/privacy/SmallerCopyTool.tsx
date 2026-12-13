import { useEffect, useRef, useState } from 'react';
import { shrinkImage } from '../../shrink/image.ts';
import { PRESETS, savedText, smallerName, worthSending, type Preset } from '../../shrink/plan.ts';
import { recordableType, shrinkVideo, videoUnavailableReason } from '../../shrink/video.ts';
import { formatSize } from '../bits.tsx';
import { sendFilesTo } from '../send.ts';

const canVideo = recordableType() !== undefined;
if (!canVideo) console.info(`bloop: smaller video is hidden: ${videoUnavailableReason()}`);

type State =
  | { kind: 'idle' }
  | { kind: 'working'; progress?: number }
  | { kind: 'ready'; copy: File; original: number }
  | { kind: 'no-gain'; original: number; copy: number }
  | { kind: 'failed' };

/** Choose a photo (or video where the browser can), see how big the smaller copy is, then send it. The original is never changed. */
export function SmallerCopyTool({ keys }: { keys: string[] }) {
  const [file, setFile] = useState<File>();
  const [preset, setPreset] = useState<Preset>(PRESETS[0]!);
  const [state, setState] = useState<State>({ kind: 'idle' });
  const run = useRef(0);
  const abort = useRef<AbortController | undefined>(undefined);

  // Stops a copy still being made when another is asked for, or when the tool is closed.
  useEffect(() => () => abort.current?.abort(), []);

  const make = async (next: File | undefined, how: Preset) => {
    abort.current?.abort();
    const mine = ++run.current;
    setFile(next);
    setPreset(how);
    if (!next) return setState({ kind: 'idle' });
    const ctl = new AbortController();
    abort.current = ctl;
    setState({ kind: 'working' });
    const made = next.type.startsWith('video/')
      ? await shrinkVideo(next, how, (p) => run.current === mine && setState({ kind: 'working', progress: p }), ctl.signal)
      : await shrinkImage(next, how).then((r) => r && { blob: r.blob, ext: '.jpg' });
    if (run.current !== mine) return;
    if (!made) return setState({ kind: 'failed' });
    if (!worthSending(next.size, made.blob.size)) {
      return setState({ kind: 'no-gain', original: next.size, copy: made.blob.size });
    }
    const copy = new File([made.blob], smallerName(next.name, made.ext), { type: made.blob.type });
    setState({ kind: 'ready', copy, original: next.size });
  };

  return (
    <div className="space-y-3">
      <label className="block text-sm font-bold text-muted" htmlFor="smaller-file">
        Choose a photo{canVideo ? ' or video' : ''}
      </label>
      <input
        id="smaller-file"
        data-testid="smaller-input"
        type="file"
        accept={canVideo ? 'image/*,video/*' : 'image/*'}
        onChange={(e) => void make(e.target.files?.[0], preset)}
      />
      {!canVideo && (
        <p data-testid="smaller-no-video" className="text-sm text-muted">
          This browser can’t make smaller videos, so only photos are offered.
        </p>
      )}
      <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="How small">
        {PRESETS.map((p) => (
          <button
            key={p.id}
            role="radio"
            aria-checked={preset.id === p.id}
            onClick={() => void make(file, p)}
            className={`btn ${preset.id === p.id ? 'tone-violet' : 'btn-quiet'}`}
          >
            {p.label}
          </button>
        ))}
      </div>
      <div data-testid="smaller-report" role="status" className="text-sm">
        {state.kind === 'working' && (
          <p>Making it smaller{state.progress !== undefined ? ` (${Math.round(state.progress * 100)}%)` : '…'}</p>
        )}
        {state.kind === 'ready' && (
          <p>
            <b>{formatSize(state.original)}</b> becomes <b>{formatSize(state.copy.size)}</b> (
            {savedText(state.original, state.copy.size)}). The original on this device is not changed.
          </p>
        )}
        {state.kind === 'no-gain' && (
          <p>
            A smaller copy would be {formatSize(state.copy)}, not smaller than the original ({formatSize(state.original)}).
            Send the original instead.
          </p>
        )}
        {state.kind === 'failed' && <p>This browser can’t read that file, so there is no smaller copy.</p>}
      </div>
      <button
        className="btn tone-pink"
        disabled={state.kind !== 'ready' || !keys.length}
        title={keys.length ? 'Send the smaller copy' : 'Pick someone first'}
        onClick={() => state.kind === 'ready' && sendFilesTo([state.copy], keys)}
      >
        Send smaller copy
      </button>
    </div>
  );
}
