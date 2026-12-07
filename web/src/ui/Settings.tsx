import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { Activity, ArrowLeft, BadgeCheck, Play, RefreshCw, Trash2, X } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { KIND_NAMES, deviceKind } from '../lib/env.ts';
import { setThemeChoice, useThemeChoice, type ThemeChoice } from '../lib/theme.ts';
import { clearHistory } from '../lib/history.ts';
import { UPDATE_TEXT, checkNow, type UpdateState } from '../lib/updates.ts';
import { NotificationSettings } from './AlertSettings.tsx';
import { SoundSettings } from './SoundSettings.tsx';
import { Diagnostics } from './Diagnostics.tsx';
import { Onboarding } from './Onboarding.tsx';
import { InstallButton } from './InstallButton.tsx';
import { UpdateRow } from './Update.tsx';

/** One screen, short sections, plain words. Everything has a sensible default. */
export function Settings({
  onClose,
  returnFocus,
}: {
  onClose: () => void;
  /** Closing puts the keyboard back on the gear. */
  returnFocus: () => void;
}) {
  const [page, setPage] = useState<'main' | 'test'>('main');
  const [intro, setIntro] = useState(false);
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content
          aria-describedby={undefined}
          data-testid="settings-screen"
          // Escape closes the replayed introduction, not Settings under it: for a moment after it
          // opens, this dialog is still the one listening.
          onEscapeKeyDown={(e) => {
            if (!intro) return;
            e.preventDefault();
            setIntro(false);
          }}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            returnFocus();
          }}
          className="fixed inset-0 z-50 flex flex-col bg-card text-text sm:inset-auto sm:left-1/2 sm:top-1/2 sm:max-h-[90dvh] sm:w-[min(92vw,34rem)] sm:-translate-x-1/2 sm:-translate-y-1/2 sm:rounded-xl sm:border sm:border-edge sm:shadow-[var(--elev-lg)]"
        >
          <div className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-2">
            {page === 'test' && (
              <button
                onClick={() => setPage('main')}
                aria-label="Back to settings"
                className="btn btn-quiet !p-3"
              >
                <ArrowLeft size={20} />
              </button>
            )}
            <Dialog.Title className="flex-1 font-display text-[22px] font-bold">
              {page === 'test' ? 'Connection test' : 'Settings'}
            </Dialog.Title>
            <Dialog.Close aria-label="Close settings" className="btn btn-quiet !p-3">
              <X size={20} />
            </Dialog.Close>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-[max(1rem,env(safe-area-inset-bottom))]">
            {page === 'test' ? (
              <Diagnostics />
            ) : (
              <>
                <You />
                <Section title="Notifications">
                  <NotificationSettings />
                  <SoundSettings />
                </Section>
                <Look />
                <Privacy />
                <Section title="Connection test">
                  <p className="text-[13px] text-muted">
                    See what your network allows, if devices have trouble connecting.
                  </p>
                  <button className="btn btn-quiet self-start" onClick={() => setPage('test')}>
                    <Activity size={16} /> Open connection test
                  </button>
                </Section>
                <About onIntro={() => setIntro(true)} />
              </>
            )}
          </div>
          {intro && <Onboarding onDone={() => setIntro(false)} />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2 border-b border-line py-4">
      <h2 className="font-display text-base font-bold">{title}</h2>
      {children}
    </section>
  );
}

function You() {
  const userName = useBloop((s) => s.userName);
  const deviceName = useBloop((s) => s.deviceName);
  const field =
    'min-h-11 w-full rounded-xl border border-edge bg-card px-3 text-base font-normal text-text';
  return (
    <Section title="You">
      <label className="flex flex-col gap-1 text-[13px] font-medium">
        Your name
        <input
          className={field}
          value={userName}
          maxLength={40}
          autoComplete="nickname"
          placeholder="Sam"
          onChange={(e) => patch({ userName: e.target.value })}
        />
      </label>
      <label className="flex flex-col gap-1 text-[13px] font-medium">
        This device’s name
        <input
          className={field}
          value={deviceName}
          maxLength={40}
          placeholder={KIND_NAMES[deviceKind()]}
          onChange={(e) => patch({ deviceName: e.target.value })}
        />
      </label>
      <p className="text-[13px] text-muted">Only people in your room see these, encrypted.</p>
    </Section>
  );
}

const THEMES: [ThemeChoice, string][] = [
  ['system', 'System'],
  ['light', 'Light'],
  ['dark', 'Dark'],
];

function Look() {
  const theme = useThemeChoice();
  const reduce = useBloop((s) => s.reduceDecor);
  return (
    <Section title="Look">
      <fieldset className="flex flex-wrap gap-x-6 text-[13px] font-medium">
        <legend className="sr-only">Theme</legend>
        {THEMES.map(([id, label]) => (
          <label key={id} className="flex min-h-11 items-center gap-2">
            <input
              type="radio"
              name="theme"
              className="size-5 accent-violet"
              checked={theme === id}
              onChange={() => setThemeChoice(id)}
            />
            {label}
          </label>
        ))}
      </fieldset>
      <Toggle
        label="Reduce effects"
        about="Less movement. Your system setting is followed too."
        checked={reduce}
        onChange={(on) => patch({ reduceDecor: on })}
      />
    </Section>
  );
}

function Toggle({
  label,
  about,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  about: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label className="flex min-h-11 items-center gap-3 text-[13px] font-medium">
      <input
        type="checkbox"
        className="size-5 shrink-0 accent-violet"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span>
        {label}
        <span className="block font-normal text-muted">{about}</span>
      </span>
    </label>
  );
}

function Privacy() {
  const { verified, verifiedNames, renames, directOnly, askFirst, autoAcceptVerified } = useBloop();
  const [clearing, setClearing] = useState<'ask' | 'done'>();
  return (
    <Section title="Privacy & security">
      <Toggle
        label="Direct only"
        about="Never use a relay. Some devices may then not connect."
        checked={directOnly}
        onChange={(on) => patch({ directOnly: on })}
      />
      <Toggle
        label="Ask me before receiving files"
        about="You see names and sizes, then accept or decline."
        checked={askFirst}
        onChange={(on) => patch({ askFirst: on })}
      />
      <Toggle
        label="Accept automatically from my verified devices"
        about="No need to ask for devices you have checked."
        checked={autoAcceptVerified}
        disabled={!askFirst}
        onChange={(on) => patch({ autoAcceptVerified: on })}
      />
      <h3 className="mt-2 text-[13px] font-bold">Verified devices</h3>
      {verified.length === 0 ? (
        <p className="text-[13px] text-muted">
          None yet. Tap the lock on someone’s desk to compare safety codes.
        </p>
      ) : (
        <ul className="flex flex-col">
          {verified.map((key) => {
            const name = renames[key] ?? verifiedNames[key] ?? 'Unnamed device';
            return (
              <li key={key} className="flex min-h-11 items-center gap-2 text-[13px] font-medium">
                <BadgeCheck size={16} aria-hidden className="shrink-0" />
                <span className="min-w-0 flex-1 truncate">
                  {name} <span className="font-normal text-muted">· {key.slice(0, 6)}</span>
                </span>
                <button
                  className="btn btn-quiet"
                  aria-label={`Remove ${name} from verified devices`}
                  onClick={() => patch({ verified: verified.filter((k) => k !== key) })}
                >
                  Remove
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <p className="mt-2 text-[13px] text-muted">
        Clear history removes the Files list, the chat, and received files you haven’t saved.
      </p>
      {clearing === 'ask' ? (
        <div className="flex flex-wrap gap-2">
          <button
            className="btn btn-quiet border-coral"
            onClick={() => void clearHistory().then(() => setClearing('done'))}
          >
            <Trash2 size={16} /> Yes, clear it
          </button>
          <button className="btn btn-quiet" onClick={() => setClearing(undefined)}>
            Keep it
          </button>
        </div>
      ) : (
        <button className="btn btn-quiet self-start" onClick={() => setClearing('ask')}>
          <Trash2 size={16} /> Clear history
        </button>
      )}
      <p role="status" className="text-[13px] text-muted">
        {clearing === 'done' && 'History cleared.'}
      </p>
    </Section>
  );
}

const PROMISES = [
  'Free: no accounts, no ads, no paid tiers, no tracking.',
  'End-to-end encrypted: only the devices involved can read files, file names, text and chat.',
  'bloop’s server only introduces devices and passes along data it can’t read. It stores no files, messages or contacts.',
  'Choose files, choose who, send.',
];

function About({ onIntro }: { onIntro: () => void }) {
  const [update, setUpdate] = useState<UpdateState | 'checking'>();
  return (
    <Section title="About">
      <p className="text-[13px] font-medium">bloop version {__APP_VERSION__}</p>
      <ul className="list-disc pl-5 text-[13px]">
        {PROMISES.map((p) => (
          <li key={p}>{p}</li>
        ))}
      </ul>
      <h3 className="mt-2 text-[13px] font-bold">What Cloudflare can see</h3>
      <p className="text-[13px]">
        Cloudflare runs bloop’s server. It can see that devices connected, when, from which internet
        address, and roughly how much data moved. It can’t see what: not your files, names, messages
        or the words in your room code.
      </p>
      <details className="text-[13px]">
        <summary className="flex min-h-11 cursor-pointer items-center font-bold">Licence</summary>
        <p className="text-muted">
          MIT License. Copyright (c) 2026 Bloop contributors. You may use, copy, change and share
          bloop, keeping this notice. It comes with no warranty. Built with open-source software.
        </p>
      </details>
      <button
        className="btn btn-quiet self-start"
        // Safari doesn't focus a clicked button: do it, so closing the introduction comes back here.
        onClick={(e) => {
          e.currentTarget.focus();
          onIntro();
        }}
      >
        <Play size={16} /> Show the introduction
      </button>
      <InstallButton className="items-start" />
      <UpdateRow />
      <button
        className="btn btn-quiet self-start"
        disabled={update === 'checking'}
        onClick={() => {
          setUpdate('checking');
          void checkNow().then(setUpdate);
        }}
      >
        <RefreshCw size={16} /> Check for updates
      </button>
      <p role="status" className="text-[13px] text-muted">
        {update === 'checking' ? 'Checking…' : update && UPDATE_TEXT[update]}
      </p>
    </Section>
  );
}
