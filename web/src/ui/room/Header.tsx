import { Suspense, lazy } from 'react';
import { Copy, Lock, LockOpen, LogOut, QrCode } from 'lucide-react';
import { formatCode, type RoomCode } from '@bloop/shared';
import type { Mesh } from '../../mesh.ts';
import { useSlice } from '../useSlice.ts';
import { Wordmark } from '../bits.tsx';
import { CopyButton } from '../CopyButton.tsx';
import { LinkDevice } from '../LinkDevice.tsx';
import { go } from '../nav.ts';
import { QrDialog } from '../QrDialog.tsx';
import { SettingsButton } from '../SettingsButton.tsx';
import { CodeTile } from './CodeTile.tsx';

// The saved rooms list is not needed to show the room: it comes after.
const RoomsDialog = lazy(() => import('./RoomsDialog.tsx'));

/** Header button words that make way for the icon on phones and laptop-width desktops. */
const COMPACT = 'max-sm:sr-only lg:max-2xl:sr-only';

/** The room's code and state, with the ways to invite, lock and leave. */
export function Header({
  code,
  link,
  mesh,
  connected,
  empty,
  atDoor,
  offline,
  withName,
  hiddenOnPhone,
}: {
  code: RoomCode;
  link: string;
  mesh?: Mesh;
  connected: number;
  empty: boolean;
  atDoor: boolean;
  offline: boolean;
  /** A 1-on-1 with this saved person: its code is never shown, and nobody else can be invited. */
  withName?: string;
  hiddenOnPhone: boolean;
}) {
  const { host, locked, joinRequests } = useSlice('host', 'locked', 'joinRequests');
  const [w1, num, w2] = formatCode(code).split('-');
  return (
    <header
      data-testid="room-header"
      className={`flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-line bg-card p-2 shadow-[var(--elev)] sm:px-3 ${hiddenOnPhone ? 'max-lg:hidden' : ''}`}
    >
      <button
        onClick={() => go('/')}
        aria-label="bloop home"
        className="order-1 min-h-11 rounded-xl px-1"
      >
        <Wordmark className="text-3xl" />
      </button>
      <div className="order-2 ml-auto flex gap-2 sm:order-4 sm:ml-0">
        <SettingsButton />
      </div>
      <div className="order-3 w-full sm:order-2 sm:w-auto">
        <div className="flex flex-wrap items-center gap-1.5">
          {withName !== undefined ? (
            <span data-testid="one-on-one-title" className="font-bold">
              1-on-1 with {withName}
            </span>
          ) : (
            <span className="text-[13px] font-medium text-muted">Room</span>
          )}
          {!empty && withName === undefined && (
            <span className="flex items-center gap-1.5" aria-hidden>
              <CodeTile text={w1} />
              <CodeTile text={num} />
              <CodeTile text={w2} />
            </span>
          )}
        </div>
        <div className="mt-1 flex flex-wrap items-center gap-x-3 text-[13px]">
          <span className="flex items-center gap-1 font-medium text-text">
            <Lock size={13} aria-hidden /> End-to-end encrypted
          </span>
          <p data-testid="status" className="text-muted">
            {locked ? 'Locked · ' : ''}Encrypted · {connected} connected
            {joinRequests.length > 0 && ` · ${joinRequests.length} waiting at the door`}
          </p>
        </div>
        {withName === undefined && (
          <span data-testid="room-code" className="sr-only">
            {formatCode(code)}
          </span>
        )}
      </div>
      <div className="order-4 flex flex-wrap gap-2 sm:order-3 sm:ml-auto">
        {!offline && !empty && !atDoor && withName === undefined && (
          <>
            <CopyButton
              text={link}
              label="Copy link"
              icon={<Copy size={18} />}
              labelClass="max-sm:sr-only"
            />
            <QrDialog link={link}>
              <button className="btn btn-quiet" title="Show a QR code to join">
                <QrCode size={18} /> <span className={COMPACT}>QR</span>
              </button>
            </QrDialog>
            <LinkDevice labelClass={COMPACT} />
          </>
        )}
        {host && !offline && withName === undefined && (
          <button
            onClick={() => mesh?.door.setLocked(!locked)}
            aria-pressed={locked}
            title={locked ? 'Let new devices join again' : 'Stop new devices from joining'}
            className="btn btn-quiet"
          >
            {locked ? <LockOpen size={18} /> : <Lock size={18} />}{' '}
            <span className={COMPACT}>{locked ? 'Unlock room' : 'Lock room'}</span>
          </button>
        )}
        {!offline && withName === undefined && (
          <Suspense fallback={null}>
            <RoomsDialog current={code.nameplate} labelClass={COMPACT} />
          </Suspense>
        )}
        <button onClick={() => go('/')} className="btn btn-quiet" title="Leave the room">
          <LogOut size={18} /> <span className={COMPACT}>Leave</span>
        </button>
      </div>
    </header>
  );
}
