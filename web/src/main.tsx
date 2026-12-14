import { createRoot } from 'react-dom/client';
import '@fontsource/inter/400.css';
import '@fontsource/inter/500.css';
import '@fontsource/inter/700.css';
import './index.css';
import { App } from './ui/App.tsx';
import { initSound } from './lib/sound.ts';
import { initNotify } from './lib/notify.ts';
import { initTray } from './platform/tray.ts';
import { initBlur } from './platform/blur.ts';
import { initUpdates } from './lib/updates.ts';
import { initInstall } from './lib/install.ts';

initSound();
initNotify();
void initTray();
initBlur();
initInstall();
void initUpdates();
// Who of your people has bloop open: loads after the first screen, and does nothing until someone is saved.
void import('./transport/presence.ts').then((m) => m.startPresence());
// A saved person knocking shows Incoming in People and, while you are away, notifies (H2).
void import('./lib/incomingNotice.ts').then((m) => m.startIncomingNotice());
// Files waiting on this device for someone knock for them, so their device shows Incoming.
void import('./transfer/outboxStore.ts').then((m) => m.startOutboxKnocks());
// Desktop app: its Rust side learns who your people are (their trust decides Tor or not).
void import('./platform/desktopContacts.ts').then(async ({ desktopPeople }) => {
  const api = desktopPeople();
  if (api) (await import('./lib/contactSync.ts')).startDesktopPeople(api);
});

// No StrictMode: its double mount would open two signaling connections for one room.
createRoot(document.getElementById('root')!).render(<App />);
