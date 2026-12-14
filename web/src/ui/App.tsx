import { Suspense, useEffect, useState } from 'react';
import { loadPrefs } from '../prefs.ts';
import { patch, useBloop } from '../store.ts';
import { useUpdate } from '../lib/updates.ts';
import { isTauri } from '../platform/desktop.ts';
import { readRoute } from './nav.ts';
import { Home } from './Home.tsx';
import { lazyAnimated } from './lazyAnimated.tsx';
import { Optional } from './Optional.tsx';
import { preloadRoom } from './preload.ts';

// Only Home is part of the first download. The room (and everything it needs: WebRTC, crypto, drag and
// drop) and the other screens load when someone opens one.
const Room = lazyAnimated(() => import('./Room.tsx').then((m) => m.Room));
const OfflineStart = lazyAnimated(() => import('./Offline.tsx').then((m) => m.OfflineStart));
const Onboarding = lazyAnimated(() => import('./Onboarding.tsx').then((m) => m.Onboarding));
const Join = lazyAnimated(() => import('./Join.tsx').then((m) => m.Join));
const Pair = lazyAnimated(() => import('./pair/Pair.tsx').then((m) => m.Pair));
const MyPeople = lazyAnimated(() => import('./MyPeople.tsx').then((m) => m.MyPeople));
const OneOnOne = lazyAnimated(() => import('./OneOnOne.tsx').then((m) => m.OneOnOne));
const Nearby = lazyAnimated(() => import('./nearby/Nearby.tsx').then((m) => m.Nearby));
const Boost = lazyAnimated(() => import('./nearby/Boost.tsx').then((m) => m.Boost));
const UpdateToast = lazyAnimated(() => import('./Update.tsx').then((m) => m.UpdateToast));

const StartupNote = lazyAnimated(() => import('./StartupNote.tsx').then((m) => m.StartupNote));

export function App() {
  const updateReady = useUpdate((s) => s.ready);
  const onboarded = useBloop((s) => s.onboarded);
  return (
    <>
      <Suspense fallback={null}>
        <Screens />
      </Suspense>
      {onboarded && isTauri() && (
        <Optional>
          <StartupNote />
        </Optional>
      )}
      {updateReady && (
        <Optional>
          <UpdateToast />
        </Optional>
      )}
    </>
  );
}

function Screens() {
  const [route, setRoute] = useState(readRoute);
  const loaded = useBloop((s) => s.prefsLoaded);
  const onboarded = useBloop((s) => s.onboarded);
  useEffect(() => {
    // The kept list of what was sent and received starts after the settings it obeys are loaded.
    void Promise.resolve(loadPrefs()).then(() => import('../lib/transferHistory.ts').then((m) => m.startHistory()));
    const f = () => setRoute(readRoute());
    addEventListener('popstate', f);
    return () => removeEventListener('popstate', f);
  }, []);
  // An invite link: get the room ready now, while the introduction shows, not after it (as Home and
  // Join do), so the knock reaches the host as soon as the person is done.
  useEffect(() => {
    if (route.page === 'room') preloadRoom();
  }, [route.page]);
  if (!loaded) return null;
  // Before any room connects, so a name typed here is there from the first hello. An invite link
  // opens its room right after.
  if (!onboarded) return <Onboarding onDone={() => patch({ onboarded: true })} />;
  if (route.page === 'room')
    return (
      <Room
        key={route.code.nameplate + route.code.password}
        code={route.code}
        create={route.create}
      />
    );
  if (route.page === 'offline')
    return route.code && route.role ? (
      <Room
        key={route.code.nameplate + route.code.password}
        code={route.code}
        create={route.role === 'host'}
        offline={route.role}
      />
    ) : (
      <OfflineStart />
    );
  if (route.page === 'join') return <Join hint={route.hint} />;
  if (route.page === 'pair') return <Pair start={route.start} />;
  if (route.page === 'people') return <MyPeople />;
  if (route.page === 'nearby') return <Nearby />;
  if (route.page === 'boost') return <Boost />;
  if (route.page === 'with') return <OneOnOne key={route.key} contactKey={route.key} />;
  return <Home />;
}
