import { Suspense, lazy, useEffect, useState } from 'react';
import { MotionConfig } from 'motion/react';
import { loadPrefs, useBloop } from '../store.ts';
import { readRoute } from './nav.ts';
import { Home } from './Home.tsx';
import { Join } from './Join.tsx';

// The room (and everything it needs: WebRTC, crypto, drag and drop) loads only when someone opens one.
const Room = lazy(() => import('./Room.tsx').then((m) => ({ default: m.Room })));
const OfflineStart = lazy(() => import('./Offline.tsx').then((m) => ({ default: m.OfflineStart })));

export function App() {
  // Reduce effects (or the OS setting) turns off movement in every animation; fades stay.
  const reduce = useBloop((s) => s.reduceDecor);
  return (
    <MotionConfig reducedMotion={reduce ? 'always' : 'user'}>
      <Suspense fallback={null}>
        <Screens />
      </Suspense>
    </MotionConfig>
  );
}

function Screens() {
  const [route, setRoute] = useState(readRoute);
  const loaded = useBloop((s) => s.prefsLoaded);
  useEffect(() => {
    loadPrefs();
    const f = () => setRoute(readRoute());
    addEventListener('popstate', f);
    return () => removeEventListener('popstate', f);
  }, []);
  if (!loaded) return null;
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
