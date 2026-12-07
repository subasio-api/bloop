import { useEffect, useState } from 'react';
import { Popover } from 'radix-ui';
import { Bell, Check, VolumeX } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { askPermission, permission, type NotifyLevel, type Permission } from '../lib/notify.ts';
import { deviceKind, isIOS } from '../lib/env.ts';
import { SoundSettings, useSound } from './SoundSettings.tsx';

const LEVELS: [NotifyLevel, string, (name: string) => string][] = [
  ['all', 'All', () => 'Files, text, requests and every chat message'],
  ['limited', 'Limited', (name) => `Only things sent to you, and chat with @${name}`],
  ['none', 'None', () => 'No popups or notifications'],
];

/** What notifies you, how much it says, and the one button that asks the browser's permission. */
export function NotificationSettings() {
  const level = useBloop((s) => s.notifyLevel);
  const discreet = useBloop((s) => s.discreet);
  const name = useBloop((s) => s.me?.name ?? 'your name');
  const [allowed, setAllowed] = useState<Permission>();
  useEffect(() => {
    void permission().then(setAllowed);
  }, []);
  return (
    <div className="flex flex-col gap-1 text-[13px] font-medium">
      <fieldset disabled={!allowed}>
        <legend className="sr-only">Notify me about</legend>
        {LEVELS.map(([id, label, about]) => (
          <label key={id} className="flex min-h-11 items-center gap-3">
            <input
              type="radio"
              name="notify-level"
              className="size-5 shrink-0 accent-violet"
              checked={level === id}
              onChange={() => patch({ notifyLevel: id })}
              aria-label={label}
            />
            <span>
              {label}
              <span className="block font-normal text-muted">{about(name)}</span>
            </span>
          </label>
        ))}
      </fieldset>
      <label className="flex min-h-11 items-center gap-3">
        <input
          type="checkbox"
          className="size-5 shrink-0 accent-violet"
          disabled={level === 'none'}
          checked={discreet}
          onChange={(e) => patch({ discreet: e.target.checked })}
          aria-label="Discreet"
        />
        <span>
          Discreet
          <span className="block font-normal text-muted">
            Notifications only say “You have a bloop!”
          </span>
        </span>
      </label>
      {level !== 'none' && allowed === 'default' && (
        <button
          className="btn tone-violet mt-1"
          onClick={() => void askPermission().then(setAllowed)}
        >
          <Bell size={16} /> Allow notifications
        </button>
      )}
      {level !== 'none' && allowed && allowed !== 'default' && (
        <p role="status" className="flex items-center gap-2 font-normal text-muted">
          {allowed === 'granted' && (
            <>
              <Check size={16} aria-hidden /> You’ll be notified when bloop is in the background.
            </>
          )}
          {allowed === 'denied' &&
            'Notifications are blocked. You can allow them in your browser’s settings.'}
          {allowed === 'unsupported' &&
            (isIOS(deviceKind())
              ? 'To get notifications, add bloop to your Home Screen.'
              : 'This browser can’t show notifications.')}
        </p>
      )}
    </div>
  );
}

/** The header's bell: notifications and sound in one place. */
export function AlertsMenu() {
  const { on } = useSound();
  return (
    <Popover.Root>
      <Popover.Trigger
        aria-label={`Notifications and sound settings. Sounds ${on ? 'on' : 'off'}`}
        title="Notifications and sound"
        data-testid="sound-toggle"
        className="btn btn-quiet !p-3"
      >
        {on ? <Bell size={20} /> : <VolumeX size={20} />}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          sideOffset={8}
          collisionPadding={12}
          aria-label="Notifications and sound"
          className="z-50 max-h-[var(--radix-popover-content-available-height)] w-80 max-w-[calc(100vw-1.5rem)] overflow-y-auto rounded-xl border border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]"
        >
          <h2 className="mb-1 font-display text-base font-bold">Notifications</h2>
          <NotificationSettings />
          <h2 className="mb-1 mt-3 border-t border-line pt-3 font-display text-base font-bold">
            Sound
          </h2>
          <SoundSettings />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
