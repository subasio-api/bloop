import { useState } from 'react';
import { Dialog } from 'radix-ui';
import {
  Combine,
  Globe,
  Laptop,
  Monitor,
  Pencil,
  ShieldCheck,
  Smartphone,
  Split,
  Tablet,
  X,
  Zap,
} from 'lucide-react';
import { patch, useBloop, type PeerView } from '../store.ts';
import {
  deviceName,
  merge,
  rename,
  splitOut,
  split,
  type Card,
  type Device,
} from '../lib/people.ts';
import type { Kind } from '../platform/device.ts';
import { ROUTE_EXPLAIN, ROUTE_LABEL } from '../lib/route.ts';
import { SecurityBody } from './Security.tsx';

const KIND_ICON: Record<Kind, typeof Laptop> = {
  iphone: Smartphone,
  android: Smartphone,
  ipad: Tablet,
  mac: Laptop,
  windows: Monitor,
  linux: Monitor,
  other: Laptop,
};
const KIND_LABEL: Record<Kind, string> = {
  iphone: 'iPhone',
  android: 'Android',
  ipad: 'iPad',
  mac: 'Mac',
  windows: 'Windows PC',
  linux: 'Linux PC',
  other: 'Device',
};

/** A name that turns into a text box on the pencil. Names are local nicknames and never leave this device. */
function EditableName({
  value,
  label,
  onSave,
  className = '',
}: {
  value: string;
  label: string;
  onSave: (name: string) => void;
  className?: string;
}) {
  const [editing, setEditing] = useState(false);
  const done = (v: string) => {
    setEditing(false);
    const name = v.trim().slice(0, 40);
    if (name && name !== value) onSave(name);
  };
  return editing ? (
    <input
      autoFocus
      defaultValue={value}
      aria-label={label}
      onBlur={(e) => done(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') done(e.currentTarget.value);
        if (e.key === 'Escape') setEditing(false);
      }}
      className="min-h-11 w-full min-w-0 rounded-lg border border-edge bg-card px-2 text-text outline-none"
    />
  ) : (
    <span className={`flex min-w-0 items-center gap-1 ${className}`}>
      <span className="truncate">{value}</span>
      <button
        type="button"
        aria-label={`${label}: rename`}
        title="Rename (only you see this)"
        onClick={() => setEditing(true)}
        className="grid size-11 shrink-0 place-items-center rounded-lg text-muted hover:text-text"
      >
        <Pencil size={14} />
      </button>
    </span>
  );
}

function DeviceRow({
  device,
  view,
  card,
}: {
  device: Device;
  view: PeerView | undefined;
  card: Card;
}) {
  const { renames, groups, verified } = useBloop();
  const [codeOpen, setCodeOpen] = useState(false);
  const Icon = KIND_ICON[device.kind];
  const name = deviceName(device, renames);
  const isVerified = verified.includes(device.key);
  const direct = view?.via && view.via !== 'relay';
  return (
    <li data-testid="person-device" data-device={device.key} className="rounded-xl border border-edge p-3">
      <div className="flex items-center gap-2">
        <Icon size={20} aria-label={KIND_LABEL[device.kind]} className="shrink-0 text-muted" />
        <EditableName
          value={name}
          label={`Device name for ${name}`}
          onSave={(n) => patch({ renames: { ...renames, [device.key]: n } })}
          className="flex-1 font-bold"
        />
        {isVerified && (
          <span
            data-testid="device-verified"
            className="grid size-6 shrink-0 place-items-center rounded-full border border-edge bg-lime text-on-lime"
          >
            <ShieldCheck size={13} aria-label="Verified" />
          </span>
        )}
      </div>
      <div className="mt-1 flex flex-wrap items-center gap-2 text-sm">
        <span className="text-muted">{KIND_LABEL[device.kind]}</span>
        {view?.via ? (
          <span
            title={ROUTE_EXPLAIN[view.via]}
            className={`inline-flex items-center gap-1 rounded-full border border-edge px-2 text-xs font-extrabold ${direct ? 'bg-lime text-on-lime' : 'bg-cyan text-on-cyan'}`}
          >
            {direct ? <Zap size={11} aria-hidden /> : <Globe size={11} aria-hidden />}
            {ROUTE_LABEL[view.via]}
          </span>
        ) : (
          <span className="text-xs text-muted">Connecting…</span>
        )}
        {view?.code && (
          <button
            type="button"
            aria-expanded={codeOpen}
            onClick={() => setCodeOpen(!codeOpen)}
            className="btn btn-quiet ml-auto"
          >
            {isVerified ? 'Safety code' : 'Verify'}
          </button>
        )}
      </div>
      {codeOpen && view && <SecurityBody view={view} name={name} onDone={() => setCodeOpen(false)} />}
      {card.group && (
        <button
          type="button"
          onClick={() => patch({ groups: splitOut(groups, device.key) })}
          className="btn btn-quiet mt-2"
        >
          <Split size={14} /> Split off this device
        </button>
      )}
    </li>
  );
}

/** Everything about one person: their devices, safety codes, local nicknames, merge and split. */
export function PersonDialog({
  card,
  cards,
  open,
  onOpenChange,
}: {
  card: Card;
  cards: Card[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { peers, groups, renames } = useBloop();
  const [mergeOpen, setMergeOpen] = useState(false);
  const others = cards.filter((c) => c.id !== card.id);
  const viewOf = (d: Device) => Object.values(peers).find((p) => p.device?.key === d.key);
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[#0f0c29]/75" />
        <Dialog.Content
          data-testid="person-dialog"
          className="fixed left-1/2 top-1/2 z-50 max-h-[90dvh] w-[min(92vw,28rem)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-edge bg-card p-5 text-text shadow-[var(--elev-lg)]"
        >
          <div className="flex items-start gap-2">
            <Dialog.Title asChild>
              <div className="min-w-0 flex-1 font-display text-2xl">
                <EditableName
                  value={card.name}
                  label={`Name for ${card.name}`}
                  onSave={(n) => {
                    const [g, r] = rename(groups, renames, card, n);
                    patch({ groups: g, renames: r });
                  }}
                />
              </div>
            </Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="grid size-11 shrink-0 place-items-center rounded-lg text-muted hover:text-text"
            >
              <X size={18} />
            </Dialog.Close>
          </div>
          <Dialog.Description className="text-sm text-muted">
            Names you set here stay on this device. Nobody else sees them.
          </Dialog.Description>

          <ul className="mt-3 flex list-none flex-col gap-2 p-0">
            {card.devices.map((d) => (
              <DeviceRow key={d.key} device={d} view={viewOf(d)} card={card} />
            ))}
          </ul>

          <div className="mt-4 flex flex-wrap gap-2">
            {others.length > 0 && (
              <button
                type="button"
                aria-expanded={mergeOpen}
                onClick={() => setMergeOpen(!mergeOpen)}
                className="btn btn-quiet"
              >
                <Combine size={14} /> Merge with…
              </button>
            )}
            {card.group && (
              <button
                type="button"
                onClick={() => {
                  patch({ groups: split(groups, card.group!.id) });
                  onOpenChange(false);
                }}
                className="btn btn-quiet"
              >
                <Split size={14} /> Split into separate devices
              </button>
            )}
          </div>
          {mergeOpen && (
            <ul className="mt-2 flex list-none flex-col gap-1 p-0">
              {others.map((c) => (
                <li key={c.id}>
                  <button
                    type="button"
                    onClick={() => {
                      patch({ groups: merge(groups, card, c) });
                      onOpenChange(false);
                    }}
                    className="flex min-h-11 w-full items-center gap-2 rounded-lg px-3 text-left hover:bg-bg2"
                  >
                    <span
                      className="size-4 rounded-full border border-edge"
                      style={{ background: c.color }}
                    />
                    Same person as {c.name}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
