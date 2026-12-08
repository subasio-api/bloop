import { useEffect, useState } from 'react';
import { Dialog } from 'radix-ui';
import { motion } from 'motion/react';
import { Bell, Check, FilePlus, Lock, Send, ServerOff, Share, UserX, Users } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { deviceKind, isIOS, isInstalled } from '../platform/device.ts';
import { askPermission, permission, type Permission } from '../platform/notifications.ts';
import { Wordmark } from './bits.tsx';

const TITLES = ['Send files and text, straight across', 'Private by design', 'What’s your name?'];

/**
 * The first-launch introduction: three short screens, skippable at any point.
 * Also replayed from Settings > About, on top of whatever is open (a room stays connected).
 */
export function Onboarding({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(0);
  const last = step === TITLES.length - 1;
  // Where the keyboard was when this opened (the replay button): closing puts it back.
  const [before] = useState(() => document.activeElement as HTMLElement | null);
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onDone()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-[#0f0c29]/75" />
        <Dialog.Content
          aria-describedby={undefined}
          data-testid="onboarding"
          onInteractOutside={(e) => e.preventDefault()}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            before?.focus();
          }}
          // The dialog itself takes focus: no ringed button, and no phone keyboard popping up.
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            (e.currentTarget as HTMLElement).focus();
          }}
          className="fixed inset-0 z-[60] flex flex-col bg-card text-text !outline-none sm:inset-auto sm:left-1/2 sm:top-1/2 sm:h-[min(36rem,92dvh)] sm:w-[min(92vw,28rem)] sm:-translate-x-1/2 sm:-translate-y-1/2 sm:rounded-xl sm:border sm:border-edge sm:shadow-[var(--elev-lg)]"
        >
          <div className="flex shrink-0 items-center justify-between gap-2 px-6 pt-4">
            <Wordmark />
            <button className="btn-ghost" onClick={onDone}>
              Skip
            </button>
          </div>
          <form
            className="flex min-h-0 flex-1 flex-col"
            onSubmit={(e) => {
              e.preventDefault();
              if (last) onDone();
              else setStep(step + 1);
            }}
          >
            <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4" aria-live="polite">
              <motion.div
                key={step}
                initial={{ opacity: 0, x: 8 }}
                animate={{ opacity: 1, x: 0 }}
                transition={{ duration: 0.2, ease: [0.23, 1, 0.32, 1] }}
                className="flex flex-col gap-6 pt-4"
              >
                <Dialog.Title className="font-display text-[28px] font-bold leading-tight">
                  {TITLES[step]}
                </Dialog.Title>
                {step === 0 && <What />}
                {step === 1 && <Privately />}
                {step === 2 && <Name />}
              </motion.div>
            </div>
            <div className="flex shrink-0 flex-col gap-3 px-6 pb-[max(1.5rem,env(safe-area-inset-bottom))]">
              <p className="text-center text-[13px] text-muted">
                Step {step + 1} of {TITLES.length}
              </p>
              <div className="flex gap-2">
                {step > 0 && (
                  <button type="button" className="btn btn-quiet" onClick={() => setStep(step - 1)}>
                    Back
                  </button>
                )}
                <button type="submit" className="btn tone-violet flex-1">
                  {last ? 'Get started' : 'Next'}
                </button>
              </div>
            </div>
          </form>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Rows({ rows }: { rows: [React.ReactNode, string, string][] }) {
  return (
    <ul className="flex flex-col gap-4">
      {rows.map(([icon, head, about]) => (
        <li key={head} className="flex items-start gap-4">
          <span aria-hidden className="grid size-12 shrink-0 place-items-center rounded-xl border border-line">
            {icon}
          </span>
          <span className="text-base font-medium">
            {head}
            <span className="block text-[13px] font-normal text-muted">{about}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

const What = () => (
  <Rows
    rows={[
      [<FilePlus key="i" size={24} />, 'Choose files', 'Or type some text to copy.'],
      [<Users key="i" size={24} />, 'Choose who', 'Your own devices, or other people’s.'],
      [<Send key="i" size={24} />, 'Send', 'Both sides open a room with the same short code.'],
    ]}
  />
);

const Privately = () => (
  <Rows
    rows={[
      [
        <Lock key="i" size={24} />,
        'End-to-end encrypted',
        'Only the devices involved can read your files, file names, text and chat.',
      ],
      [
        <ServerOff key="i" size={24} />,
        'Nothing kept on a server',
        'bloop’s server introduces devices and passes along only data it can’t read.',
      ],
      [<UserX key="i" size={24} />, 'No accounts', 'Free, with no ads and no tracking.'],
    ]}
  />
);

function Name() {
  const userName = useBloop((s) => s.userName);
  const ios = isIOS(deviceKind());
  return (
    <div className="flex flex-col gap-4">
      <label className="flex flex-col gap-1 text-[13px] font-medium">
        Your name
        <input
          className="min-h-11 w-full rounded-xl border border-edge bg-card px-3 text-base font-normal text-text"
          value={userName}
          maxLength={40}
          autoComplete="nickname"
          placeholder="Sam"
          onChange={(e) => patch({ userName: e.target.value })}
        />
      </label>
      <p className="text-[13px] text-muted">
        It shows on your desk, to people in your room only. You can leave it empty.
      </p>
      {ios && (isInstalled() ? <AllowNotifications /> : <AddToHomeScreen />)}
    </div>
  );
}

const AddToHomeScreen = () => (
  <p className="flex items-start gap-3 rounded-xl border border-line p-4 text-[13px]">
    <Share size={20} aria-hidden className="shrink-0" />
    <span>
      <strong className="block">Add bloop to your Home Screen</strong>
      Tap the Share button in Safari, then “Add to Home Screen”.
    </span>
  </p>
);

/** Only in the installed iOS app, where a button press is what allows notifications. */
function AllowNotifications() {
  const [allowed, setAllowed] = useState<Permission>();
  useEffect(() => {
    void permission().then(setAllowed);
  }, []);
  if (allowed === 'default')
    return (
      <button
        type="button"
        className="btn btn-quiet"
        onClick={() => void askPermission().then(setAllowed)}
      >
        <Bell size={16} /> Allow notifications
      </button>
    );
  return (
    <p role="status" className="flex items-center gap-2 text-[13px] text-muted">
      {allowed === 'granted' && (
        <>
          <Check size={16} aria-hidden /> Notifications are on.
        </>
      )}
      {allowed === 'denied' && 'Notifications are off. You can allow them in iPhone Settings.'}
    </p>
  );
}
