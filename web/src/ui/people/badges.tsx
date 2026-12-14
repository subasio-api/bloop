import { useState } from 'react';
import { Popover } from 'radix-ui';
import { Globe, Lock, Rocket, ShieldCheck, Trophy, Zap } from 'lucide-react';
import type { PeerView } from '../../store.ts';
import { ROUTE_EXPLAIN, ROUTE_LABEL } from '../../lib/route.ts';
import { SecurityBody } from '../Security.tsx';
import { BoostDialog } from '../nearby/BoostDialog.tsx';

const PANEL =
  'z-50 max-h-(--radix-popover-content-available-height) w-72 overflow-y-auto max-w-[calc(100vw-1.5rem)] rounded-xl border border-edge bg-card p-4 text-text shadow-[var(--elev-lg)]';

/** Rounds won in the current game, shown as a small badge on a desk. */
export function ScoreBadge({ score }: { score: number }) {
  return (
    <span
      data-testid="score"
      title="Rounds won in this game"
      className="flex items-center gap-0.5 rounded-full border border-edge bg-sunny px-1.5 text-[11px] font-extrabold text-on-sunny"
    >
      <Trophy size={10} aria-hidden /> {score}
    </span>
  );
}

export function VerifiedBadge() {
  return (
    <span
      data-testid="verified"
      title="Verified: you checked the safety code"
      className="grid size-5 place-items-center rounded-full border border-edge bg-lime text-on-lime"
    >
      <ShieldCheck size={11} aria-label="Verified" />
    </span>
  );
}

export function ConnectionBadge({ view }: { view: PeerView }) {
  const [open, setOpen] = useState(false);
  const [boost, setBoost] = useState(false);
  if (!view.via) return null;
  const direct = view.via === 'local' || view.via === 'internet';
  return (
    <>
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger
          data-testid="via"
          aria-label={`Connection: ${ROUTE_LABEL[view.via]}. Tap for details`}
          className={`inline-flex items-center gap-0.5 whitespace-nowrap rounded-full border-2 border-edge px-1.5 text-[11px] font-extrabold ${direct ? 'bg-lime text-on-lime' : 'bg-cyan text-on-cyan'}`}
        >
          {direct ? <Zap size={11} aria-hidden /> : <Globe size={11} aria-hidden />}
          {ROUTE_LABEL[view.via]}
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content
            data-testid="via-panel"
            sideOffset={8}
            collisionPadding={12}
            className={PANEL}
          >
            <p className="font-display text-lg">{ROUTE_LABEL[view.via]}</p>
            <p className="text-sm text-muted">{ROUTE_EXPLAIN[view.via]}</p>
            {(view.via === 'slow' || view.via === 'relay') && (
              <button
                data-testid="boost-speed"
                className="btn tone-cyan mt-3"
                onClick={() => {
                  setOpen(false);
                  setBoost(true);
                }}
              >
                <Rocket size={16} aria-hidden /> Boost speed
              </button>
            )}
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
      {boost && <BoostDialog open onOpenChange={setBoost} />}
    </>
  );
}

/** The lock on an orb opens what protects the connection, with the four-fruit code to compare. */
export function SecurityLock({ view, name }: { view: PeerView; name: string }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        aria-label={`Security with ${name}`}
        title="Security"
        className="grid size-5 place-items-center rounded-full border-2 border-edge bg-card text-text"
      >
        <Lock size={11} />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-testid="security-panel"
          sideOffset={8}
          collisionPadding={12}
          className={PANEL}
        >
          <p className="font-display text-lg">End-to-end encrypted</p>
          <p className="text-sm text-muted">{view.via ? ROUTE_LABEL[view.via] : 'Connecting…'}</p>
          <SecurityBody view={view} name={name} onDone={() => setOpen(false)} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
