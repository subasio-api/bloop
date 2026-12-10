import { DropdownMenu } from 'radix-ui';
import {
  ArrowDown,
  ArrowUp,
  Combine,
  FileUp,
  MoreHorizontal,
  Pencil,
  ShieldCheck,
  Split,
  UserCheck,
  UserPlus,
} from 'lucide-react';
import { patch, useBloop } from '../../store.ts';
import { merge, split, type Card } from '../../lib/people.ts';
import { useSavedKeys } from './useSaved.ts';

const CONTENT =
  'z-50 min-w-48 rounded-xl border border-edge bg-card p-1.5 text-text shadow-[var(--elev-lg)]';
const ITEM =
  'flex cursor-pointer items-center gap-2 rounded-lg px-3 py-2 outline-none data-[highlighted]:bg-bg2';

const Dot = ({ color }: { color: string }) => (
  <span className="size-4 rounded-full border-2 border-edge" style={{ background: color }} />
);

/** "Merge into…" button used by the join toast. */
export function MergeMenu({
  card,
  cards,
  onDone,
}: {
  card: Card;
  cards: Card[];
  onDone?: () => void;
}) {
  const groups = useBloop((s) => s.groups);
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger className="btn-ghost !text-text">
        <Combine size={14} /> Merge
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content sideOffset={6} className={CONTENT}>
          <DropdownMenu.Label className="px-3 py-1 text-xs font-extrabold text-muted">
            Merge {card.name} into…
          </DropdownMenu.Label>
          {cards
            .filter((c) => c.id !== card.id)
            .map((c) => (
              <DropdownMenu.Item
                key={c.id}
                onSelect={() => {
                  patch({ groups: merge(groups, card, c) });
                  onDone?.();
                }}
                className={ITEM}
              >
                <Dot color={c.color} /> {c.name}
              </DropdownMenu.Item>
            ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** "Save to my people": every device on this desk, under the desk's name. Already saved: says so. */
function SaveItem({ card }: { card: Card }) {
  const saved = useSavedKeys();
  const keyChanged = useBloop((s) => s.keyChanged);
  // A device whose key changed since you checked it is held: nothing is saved until it is checked again.
  const devices = card.devices.filter((d) => !keyChanged[d.key]);
  if (!saved || !devices.length) return null;
  if (devices.every((d) => saved.has(d.key)))
    return (
      <DropdownMenu.Item disabled className={`${ITEM} text-muted`}>
        <UserCheck size={14} /> In my people
      </DropdownMenu.Item>
    );
  // The saving code (key agreement included) loads on the first save.
  const save = () =>
    void import('../../room/remember.ts').then(async ({ remember }) => {
      for (const d of devices)
        if (!saved.has(d.key)) await remember(d, { name: card.name, color: card.color });
    }).catch(() => patch({ warning: `Couldn’t save ${card.name} on this device. Try again.` }));
  return (
    <DropdownMenu.Item onSelect={save} className={ITEM}>
      <UserPlus size={14} /> Save to my people
    </DropdownMenu.Item>
  );
}

/** The "…" menu on a person's desk. */
export function OrbMenu({
  card,
  cards,
  onRename,
  onDetails,
  onAsk,
  onShove,
}: {
  card: Card;
  cards: Card[];
  onRename: () => void;
  onDetails: () => void;
  onAsk: () => void;
  onShove: (how: 'closer' | 'back') => void;
}) {
  const { groups } = useBloop();
  const others = cards.filter((c) => c.id !== card.id);
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger
        aria-label={`More for ${card.name}`}
        title="Rename or merge"
        className="absolute -right-1 -top-1 grid size-6 place-items-center rounded-full border-2 border-edge bg-card text-text"
      >
        <MoreHorizontal size={14} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content sideOffset={6} className={CONTENT}>
          <DropdownMenu.Item onSelect={onRename} className={ITEM}>
            <Pencil size={14} /> Rename
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={onDetails} className={ITEM}>
            <ShieldCheck size={14} /> Devices and safety…
          </DropdownMenu.Item>
          <SaveItem card={card} />
          <DropdownMenu.Item onSelect={onAsk} className={ITEM}>
            <FileUp size={14} /> Request a file…
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => onShove('closer')} className={ITEM}>
            <ArrowDown size={14} /> Bring closer
          </DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => onShove('back')} className={ITEM}>
            <ArrowUp size={14} /> Move to back
          </DropdownMenu.Item>
          {others.length > 0 && (
            <DropdownMenu.Label className="px-3 pt-2 text-xs font-extrabold text-muted">
              <Combine size={12} className="mr-1 inline" /> Same person as…
            </DropdownMenu.Label>
          )}
          {others.map((c) => (
            <DropdownMenu.Item
              key={c.id}
              onSelect={() => patch({ groups: merge(groups, card, c) })}
              className={ITEM}
            >
              <Dot color={c.color} />
              Merge with {c.name}
            </DropdownMenu.Item>
          ))}
          {card.group && (
            <DropdownMenu.Item
              onSelect={() => patch({ groups: split(groups, card.group!.id) })}
              className={ITEM}
            >
              <Split size={14} /> Split into separate devices
            </DropdownMenu.Item>
          )}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
