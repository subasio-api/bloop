import { useSyncExternalStore } from 'react';
import { Popover } from 'radix-ui';
import { Play, Volume2, VolumeX } from 'lucide-react';
import { onSoundChange, setSoundSettings, soundSettings, testSound } from '../lib/sound.ts';

const useSound = () => useSyncExternalStore(onSoundChange, soundSettings);

/** On/off, volume and "only things sent to me". Saved on this device. */
export function SoundSettings() {
  const { on, volume, onlyDirect } = useSound();
  return (
    <div className="flex flex-col gap-1 text-[13px] font-medium">
      <label className="flex min-h-11 items-center gap-3">
        <input
          type="checkbox"
          className="size-5 accent-violet"
          checked={on}
          onChange={(e) => setSoundSettings({ on: e.target.checked })}
        />
        Play sounds
      </label>
      <label className="flex min-h-11 items-center gap-3">
        Volume
        <input
          type="range"
          min={0}
          max={100}
          step={5}
          className="h-11 min-w-0 flex-1 accent-violet"
          disabled={!on}
          value={Math.round(volume * 100)}
          onChange={(e) => setSoundSettings({ volume: Number(e.target.value) / 100 })}
        />
      </label>
      <label className="flex min-h-11 items-center gap-3">
        <input
          type="checkbox"
          className="size-5 shrink-0 accent-violet"
          disabled={!on}
          checked={onlyDirect}
          onChange={(e) => setSoundSettings({ onlyDirect: e.target.checked })}
        />
        Only for things sent to me
      </label>
      <button className="btn btn-quiet mt-1" disabled={!on} onClick={testSound}>
        <Play size={16} /> Test sound
      </button>
    </div>
  );
}

/** The header's speaker button: opens the sound settings. */
export function SoundMenu() {
  const { on } = useSound();
  return (
    <Popover.Root>
      <Popover.Trigger
        aria-label={on ? 'Sounds on. Sound settings' : 'Sounds off. Sound settings'}
        title="Sound settings"
        data-testid="sound-toggle"
        className="btn btn-quiet !p-3"
      >
        {on ? <Volume2 size={20} /> : <VolumeX size={20} />}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          sideOffset={8}
          collisionPadding={12}
          aria-label="Sound settings"
          className="z-50 w-72 max-w-[calc(100vw-1.5rem)] rounded-xl border border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
        >
          <SoundSettings />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
