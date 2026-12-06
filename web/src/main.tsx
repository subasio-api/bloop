import { createRoot } from 'react-dom/client';
import '@fontsource/space-grotesk/500.css';
import '@fontsource/space-grotesk/700.css';
import './index.css';
import { App } from './ui/App.tsx';

// No StrictMode: its double mount would open two signaling connections for one room.
createRoot(document.getElementById('root')!).render(<App />);
