import { useEffect, useState } from 'react';
import { loadPrefs, useBeam } from '../store.ts';
import { readRoute } from './nav.ts';
import { Home } from './Home.tsx';
import { Join } from './Join.tsx';
import { Room } from './Room.tsx';

export function App() {
  const [route, setRoute] = useState(readRoute);
  const loaded = useBeam((s) => s.prefsLoaded);
  useEffect(() => {
    loadPrefs();
    const f = () => setRoute(readRoute());
    addEventListener('popstate', f);
    return () => removeEventListener('popstate', f);
  }, []);
  if (!loaded) return null;
  if (route.page === 'room') return <Room key={route.code.nameplate + route.code.password} code={route.code} create={route.create} />;
  if (route.page === 'join') return <Join hint={route.hint} />;
  return <Home />;
}
