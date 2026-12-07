import { useState } from 'react';
import { Download, Share } from 'lucide-react';
import { promptInstall, useInstallWay } from '../lib/install.ts';

/** "Install bloop", shown only where installing is possible. iPhone and iPad get short steps. */
export function InstallButton({ className = '' }: { className?: string }) {
  const way = useInstallWay();
  const [guide, setGuide] = useState(false);
  if (!way) return null;
  return (
    <div className={`flex flex-col gap-2 ${className}`}>
      <button
        className="btn btn-quiet"
        aria-expanded={way === 'guide' ? guide : undefined}
        onClick={() => (way === 'prompt' ? promptInstall() : setGuide(!guide))}
      >
        <Download size={18} /> Install bloop
      </button>
      {way === 'guide' && guide && (
        <ol
          data-testid="install-guide"
          className="list-decimal rounded-xl border border-edge bg-card py-3 pl-8 pr-4 text-left text-sm"
        >
          <li>
            Tap the Share button <Share size={14} aria-hidden className="inline" /> in your browser.
          </li>
          <li>Choose “Add to Home Screen”.</li>
          <li>Tap “Add”, then open bloop from your Home Screen.</li>
        </ol>
      )}
    </div>
  );
}
