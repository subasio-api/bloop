import { useMemo, useState } from 'react';
import { cleanLinksIn } from '../../privacy/cleanLink.ts';
import { current } from '../hooks.ts';
import { notify } from '../send.ts';

/** Paste text with links; see where each goes and which tracking parts come out; send the clean text. */
export function LinkTool({ canSend }: { canSend: boolean }) {
  const [text, setText] = useState('');
  const { text: clean, links } = useMemo(() => cleanLinksIn(text), [text]);
  const removed = links.reduce((n, l) => n + l.removed.length, 0);
  return (
    <div className="space-y-3">
      <label htmlFor="clean-text" className="block text-sm font-bold text-muted">
        Paste a link, or text with links
      </label>
      <textarea
        id="clean-text"
        value={text}
        onChange={(e) => setText(e.target.value)}
        rows={3}
        className="w-full rounded-lg border border-edge bg-transparent p-2 text-text"
        placeholder="https://…"
      />
      {links.length > 0 && (
        <ul data-testid="link-report" className="space-y-1 text-sm">
          {links.map((l, i) => (
            <li key={i}>
              <b>{l.domain}</b>{' '}
              {l.signed
                ? '— signed link, left exactly as it is'
                : l.removed.length
                  ? `— took out ${l.removed.join(', ')}`
                  : '— nothing to remove'}
            </li>
          ))}
        </ul>
      )}
      {removed > 0 && (
        <output data-testid="link-clean" className="block break-all rounded-lg bg-black/10 p-2 text-sm">
          {clean}
        </output>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          className="btn btn-quiet"
          disabled={!clean.trim()}
          onClick={() => void navigator.clipboard?.writeText(clean).then(() => notify('Copied.'))}
        >
          Copy
        </button>
        <button
          className="btn tone-pink"
          disabled={!clean.trim() || !canSend}
          title={canSend ? 'Send this text' : 'Pick someone first'}
          onClick={() => {
            current.mesh?.sendText(clean);
            setText('');
            notify('Sent.');
          }}
        >
          Send {removed > 0 ? 'cleaned text' : 'text'}
        </button>
      </div>
    </div>
  );
}
