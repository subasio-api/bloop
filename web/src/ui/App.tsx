import { Suspense, lazy, useEffect, useState } from 'react';
import { MotionConfig } from 'motion/react';
import { loadPrefs, patch, useBloop } from '../store.ts';
import { readRoute } from './nav.ts';
import { Home } from './Home.tsx';
import { Join } from './Join.tsx';
import { UpdateToast } from './Update.tsx';

// The room (and everything it needs: WebRTC, crypto, drag and drop) loads only when someone opens one.
const Room = lazy(() => import('./Room.tsx').then((m) => ({ default: m.Room })));
const OfflineStart = lazy(() => import('./Offline.tsx').then((m) => ({ default: m.OfflineStart })));
const Onboarding = lazy(() => import('./Onboarding.tsx').then((m) => ({ default: m.Onboarding })));

export function App() {
  // Reduce effects (or the OS setting) turns off movement in every animation; fades stay.
  const reduce = useBloop((s) => s.reduceDecor);
  return (
    <MotionConfig reducedMotion={reduce ? 'always' : 'user'}>
      <Suspense fallback={null}>
        <Screens />
      </Suspense>
      <UpdateToast />
    </MotionConfig>
  );
}

function Screens() {
  const [route, setRoute] = useState(readRoute);
  const loaded = useBloop((s) => s.prefsLoaded);
  const onboarded = useBloop((s) => s.onboarded);
  useEffect(() => {
    loadPrefs();
    const f = () => setRoute(readRoute());
    addEventListener('popstate', f);
    return () => removeEventListener('popstate', f);
  }, []);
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
  return <Home />;
}
