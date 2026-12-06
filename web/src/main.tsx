import { createRoot } from 'react-dom/client';
import '@fontsource/lilita-one/400.css';
import '@fontsource/nunito/600.css';
import '@fontsource/nunito/800.css';
import './index.css';
import { App } from './ui/App.tsx';

// No StrictMode: its double mount would open two signaling connections for one room.
createRoot(document.getElementById('root')!).render(<App />);
