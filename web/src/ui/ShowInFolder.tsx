import { useState } from 'react';
import { FolderOpen } from 'lucide-react';
import { fileManagerName, saveLocationApi } from '../platform/saveLocation.ts';

/** "Show in Explorer" for a file the desktop app saved; nothing in a browser. */
export function ShowInFolder({ path }: { path: string }) {
  const [api] = useState(() => saveLocationApi());
  const [failed, setFailed] = useState(false);
  if (!api) return null;
  return (
    <button
      data-testid="show-in-folder"
      className="btn-ghost !py-1.5"
      title={failed ? 'That file is no longer in your save folder' : path}
      onClick={() => {
        setFailed(false);
        api.reveal(path).catch(() => setFailed(true));
      }}
    >
      <FolderOpen size={16} /> {failed ? 'Not found' : `Show in ${fileManagerName()}`}
    </button>
  );
}
