import { useEffect, useState } from 'react';
import { FolderOpen } from 'lucide-react';
import { fileManagerName, saveLocationApi, type SaveView } from '../../platform/saveLocation.ts';

/** Where the desktop app saves received files; change it, go back to Downloads, or open it. */
export function SaveLocation() {
  const [api] = useState(() => saveLocationApi());
  const [view, setView] = useState<SaveView>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    api?.get().then(setView, () => setFailed(true));
  }, [api]);
  if (!api) return null;
  const run = (p: Promise<SaveView | null | void>) => {
    setFailed(false);
    p.then((v) => v && setView(v), () => setFailed(true));
  };
  return (
    <div className="flex flex-col gap-2 text-[13px]">
      <p className="font-medium">
        Saved files go to
        <span data-testid="save-folder" className="block break-all font-normal text-muted">
          {view ? `${view.folder}${view.custom ? '' : ' (Downloads)'}` : '…'}
        </span>
      </p>
      <div className="flex flex-wrap gap-2">
        <button className="btn btn-quiet" onClick={() => run(api.choose())}>
          Change folder…
        </button>
        {view?.custom && (
          <button className="btn btn-quiet" onClick={() => run(api.reset())}>
            Use Downloads
          </button>
        )}
        <button className="btn btn-quiet" onClick={() => run(api.reveal())}>
          <FolderOpen size={16} /> Show in {fileManagerName()}
        </button>
      </div>
      {failed && (
        <p role="alert" className="text-muted">
          That didn’t work. The folder may be gone or not allowed.
        </p>
      )}
    </div>
  );
}
