import { useState } from 'react';
import { ShieldCheck } from 'lucide-react';
import { formatCode, roomLink, type RoomCode } from '@bloop/shared';
import { useBloop } from '../store.ts';
import { useSlice } from './useSlice.ts';
import { BloopToast } from './BloopToast.tsx';
import { People } from './People.tsx';
import { SendBox } from './SendBox.tsx';
import { Inbox } from './Inbox.tsx';
import { TransferErrors } from './TransferErrors.tsx';
import { Chat } from './Chat.tsx';
import { JoinToast } from './JoinToast.tsx';
import { DropAnywhere } from './DropAnywhere.tsx';
import { OfflinePair } from './Offline.tsx';
import { JoinBanner, WaitingToBeLetIn } from './Door.tsx';
import { Alerts } from './room/Alerts.tsx';
import { EmptyRoom } from './room/EmptyRoom.tsx';
import { pageOrigin } from '../platform/page.ts';
import { FirstVisitHint } from './room/FirstVisitHint.tsx';
import { Header } from './room/Header.tsx';
import { Waiting } from './room/Waiting.tsx';
import { OneOnOneWaiting } from './room/OneOnOneWaiting.tsx';
import { Tabs, type Tab } from './room/Tabs.tsx';
import { useMesh } from './room/useMesh.ts';
import { SwitchWaiting } from './room/SwitchWaiting.tsx';

export function Room({
  code,
  create,
  offline,
  oneOnOne,
}: {
  code: RoomCode;
  create: boolean;
  /** Pairing over QR codes with no server; the value says which side of the exchange this device is. */
  offline?: 'host' | 'guest';
  /** A 1-on-1 with a saved person: no code to show, and only they can come in. */
  oneOnOne?: { key: string; name: string };
}) {
  const { status, peers, waiting, joinRequests } = useSlice('status', 'peers', 'waiting', 'joinRequests');
  const hostName = useBloop((s) => s.hostName);
  const mesh = useMesh(code, create, offline, oneOnOne?.key);
  // Phones show one section at a time; desktop shows them all and ignores this.
  const [tab, setTab] = useState<Tab>('room');
  const link = roomLink(pageOrigin(), code);

  const others = Object.values(peers).filter((p) => !p.held);
  const connected = others.filter((p) => p.state === 'connected').length + 1;
  const empty = status === 'open' && others.length === 0 && !offline && !waiting;
  // A newcomer sees the door, not the room. Only the host is visible from there.
  const atDoor = waiting && status === 'open';

  return (
    <div className="flex h-dvh flex-col lg:flex-row">
      <main
        className={`flex min-h-0 flex-col gap-3 p-3 lg:flex-1 lg:overflow-y-auto lg:p-4 ${tab === 'chat' ? '' : 'max-lg:flex-1'}`}
      >
        {/* Desktop: everything needed to send fits one screen, with the top of the feed below it. */}
        <div
          className={`contents lg:flex lg:shrink-0 lg:flex-col lg:gap-3 ${empty ? 'lg:min-h-[calc(100%-5rem)]' : ''}`}
        >
          <div
            className={`flex flex-col gap-3 max-lg:order-1 lg:flex-1 ${tab === 'room' ? 'max-lg:min-h-0 max-lg:flex-1 max-lg:overflow-y-auto' : 'max-lg:shrink-0'}`}
          >
            <Header
              code={code}
              link={link}
              mesh={mesh}
              connected={connected}
              empty={empty}
              atDoor={atDoor}
              offline={!!offline}
              withName={oneOnOne?.name}
              hiddenOnPhone={tab === 'chat'}
            />
            <Alerts />
            <SwitchWaiting />

            {offline &&
              mesh &&
              status === 'open' &&
              !others.some((p) => p.state === 'connected') && (
                <OfflinePair mesh={mesh} role={offline} />
              )}
            <div
              className={`flex shrink-0 flex-col gap-3 lg:flex-1 lg:shrink ${tab === 'room' ? '' : 'max-lg:hidden'}`}
            >
              {oneOnOne && (empty || atDoor) ? (
                // The joining side of a 1-on-1 is let in by itself: no door to show.
                <OneOnOneWaiting contactKey={oneOnOne.key} name={oneOnOne.name} />
              ) : atDoor ? (
                <WaitingToBeLetIn
                  hostName={hostName}
                  hostHere={Object.keys(peers).length > 0}
                />
              ) : empty && joinRequests.length === 0 ? (
                <EmptyRoom link={link} tiles={formatCode(code).split('-')} />
              ) : (
                <>
                  {others.some((p) => p.state === 'connected') && <FirstVisitHint />}
                  <People />
                </>
              )}
            </div>
          </div>
          {/* Alone in a 1-on-1 the send bar stays, so files can wait for them. */}
          {(oneOnOne || (!empty && !atDoor)) && (
            <div className={`shrink-0 max-lg:order-3 ${tab === 'chat' ? 'max-lg:hidden' : ''}`}>
              <SendBox />
              <Waiting />
            </div>
          )}
        </div>
        <div
          className={`flex flex-col gap-3 max-lg:order-2 ${tab === 'files' ? 'max-lg:min-h-0 max-lg:flex-1 max-lg:overflow-y-auto' : 'max-lg:hidden'}`}
        >
          <TransferErrors />
          <Inbox />
          <p className="flex items-center gap-2 text-xs text-muted">
            <ShieldCheck size={14} className="shrink-0" /> End-to-end encrypted. If the four fruits
            on a card match the ones on that device, the connection is verified.
          </p>
        </div>
      </main>
      <Chat active={tab === 'chat'} />
      <Tabs tab={tab} onPick={setTab} />
      <JoinBanner
        requests={joinRequests}
        onAllow={(id) => mesh?.door.allow(id)}
        onDeny={(id) => mesh?.door.deny(id)}
      />
      <JoinToast />
      <BloopToast onOpen={setTab} />
      <DropAnywhere />
    </div>
  );
}
