import { useState } from 'react';

const MAX_LINES = 6;
const MAX_CHARS = 500;

/** True when a text is long enough to be folded. */
export function isLong(text: string): boolean {
  return text.length > MAX_CHARS || text.split('\n').length > MAX_LINES;
}

/** Text folded to six lines / 500 characters with a Show more / Show less toggle. */
export function FoldedText({ text, className = '' }: { text: string; className?: string }) {
  const [open, setOpen] = useState(false);
  const long = isLong(text);
  const shown =
    long && !open ? text.split('\n').slice(0, MAX_LINES).join('\n').slice(0, MAX_CHARS) : text;
  return (
    <div>
      <p className={`whitespace-pre-wrap break-words ${className}`}>
        {shown}
        {long && !open ? '…' : ''}
      </p>
      {long && (
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          className="mt-1 min-h-6 text-sm font-bold text-violet underline"
        >
          {open ? 'Show less' : 'Show more'}
        </button>
      )}
    </div>
  );
}
