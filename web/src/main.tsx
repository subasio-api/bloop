import { createRoot } from 'react-dom/client';
import '@fontsource/inter/400.css';
import '@fontsource/inter/500.css';
import '@fontsource/inter/700.css';
import './index.css';
import { App } from './ui/App.tsx';
import { initSound } from './lib/sound.ts';
import { initNotify } from './lib/notify.ts';
import { initUpdates } from './lib/updates.ts';
import { initInstall } from './lib/install.ts';

initSound();
initNotify();
initInstall();
void initUpdates();

// No StrictMode: its double mount would open two signaling connections for one room.
createRoot(document.getElementById('root')!).render(<App />);
