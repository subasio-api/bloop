import { Gamepad2, Palette, Wand2 } from 'lucide-react';
import { patch } from '../../store.ts';
import { useSlice } from '../useSlice.ts';

/** Above the room: pick everyone or no one, games, decorating and tidying up. */
export function Toolbar({ keys, many }: { keys: string[]; many: boolean }) {
  const { excluded, gaming, decorating } = useSlice('excluded', 'gaming', 'decorating');
  // On phones the room comes first and these tools sit under it.
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm text-muted max-lg:order-1">
      <span className="font-display text-xl text-text">Send to</span>
      <button
        className="btn-ghost"
        onClick={() => patch({ excluded: excluded.filter((k) => !keys.includes(k)) })}
      >
        Select all
      </button>
      <button
        className="btn-ghost"
        onClick={() => patch({ excluded: [...new Set([...excluded, ...keys])] })}
      >
        Clear
      </button>
      <p
        title="Tap a person to pick them. Drag a desk to move it. Hold one desk on another to merge them."
        className="max-lg:order-1 max-lg:w-full lg:min-w-0 lg:flex-1 lg:truncate"
      >
        Tap a person to pick them. Drag a desk to move it.
        {many && ' Hold one desk on another to merge them.'}
      </p>
      <button
        className="btn-ghost ml-auto"
        aria-pressed={gaming}
        title="Play a game with someone here"
        onClick={() => patch({ gaming: !gaming })}
      >
        <Gamepad2 size={14} /> Games
      </button>
      <button
        className="btn-ghost"
        aria-pressed={decorating}
        title="Change how the room looks"
        onClick={() => patch({ decorating: !decorating })}
      >
        <Palette size={14} /> Decorate
      </button>
      <button
        className="btn-ghost"
        title="Put everyone back in their default places"
        onClick={() => patch({ layout: {} })}
      >
        <Wand2 size={14} /> Tidy up
      </button>
    </div>
  );
}
