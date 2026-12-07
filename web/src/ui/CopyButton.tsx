import { useState } from 'react';
import { Check } from 'lucide-react';

export function CopyButton({
  text,
  label,
  icon,
  className = '',
  labelClass,
}: {
  /** A function is called on the click, for text that changes (a debug report). */
  text: string | (() => string);
  label: string;
  icon?: React.ReactNode;
  className?: string;
  /** For places that hide the words on small screens; the button keeps its name. */
  labelClass?: string;
}) {
  const [done, setDone] = useState(false);
  return (
    <button
      onClick={async () => {
        await navigator.clipboard.writeText(typeof text === 'function' ? text() : text).catch(() => {});
        setDone(true);
        setTimeout(() => setDone(false), 1500);
      }}
      className={`btn btn-quiet ${className}`}
    >
      {done ? <Check size={18} /> : icon}
      <span aria-live="polite" className={labelClass}>
        {done ? 'Copied' : label}
      </span>
    </button>
  );
}
