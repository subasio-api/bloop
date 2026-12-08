import { useEffect, useState } from 'react';
import { Bell, Check } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import type { NotifyLevel } from '../lib/notify.ts';
import { askPermission, permission, type Permission } from '../platform/notifications.ts';
import { KIND_NAMES, deviceKind, isIOS } from '../platform/device.ts';
import { cleanName } from '../lib/people.ts';

const LEVELS: [NotifyLevel, string, (name: string) => string][] = [
  ['all', 'All', () => 'Files, text, requests and every chat message'],
  ['limited', 'Limited', (name) => `Only things sent to you, and chat with @${name}`],
  ['none', 'None', () => 'No popups or notifications'],
];

/** What notifies you, how much it says, and the one button that asks the browser's permission. */
export function NotificationSettings() {
  const level = useBloop((s) => s.notifyLevel);
  const discreet = useBloop((s) => s.discreet);
  const name = useBloop(
    (s) => cleanName(s.userName) ?? cleanName(s.deviceName) ?? KIND_NAMES[deviceKind()],
  );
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
