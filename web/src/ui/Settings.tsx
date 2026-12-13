import { useState } from 'react';
import { Dialog } from 'radix-ui';
import { Activity, ArrowLeft, X } from 'lucide-react';
import { patch, useBloop } from '../store.ts';
import { KIND_NAMES, deviceKind } from '../platform/device.ts';
import { setThemeChoice, useThemeChoice, type ThemeChoice } from '../lib/theme.ts';
import { NotificationSettings } from './AlertSettings.tsx';
import { SoundSettings } from './SoundSettings.tsx';
import { Diagnostics } from './Diagnostics.tsx';
import { Onboarding } from './Onboarding.tsx';
import { About } from './settings/About.tsx';
import { Connections } from './settings/Connections.tsx';
import { DataUse } from './settings/DataUse.tsx';
import { TransferHistory } from './settings/TransferHistory.tsx';
import { Section, Toggle } from './settings/parts.tsx';
import { Privacy } from './settings/Privacy.tsx';
import { Startup } from './settings/Startup.tsx';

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
                <Startup />
                <DataUse />
                <TransferHistory />
                <Connections />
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

