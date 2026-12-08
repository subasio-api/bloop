import { signalTls } from './csp.ts';

/** Signaling server host. In dev it's this page's own host (Vite proxies it); in production set VITE_SIGNAL_HOST. */
const configured: string | undefined = import.meta.env.VITE_SIGNAL_HOST || undefined;
export const SIGNAL_HOST: string = configured ?? location.host;
const tls = signalTls(configured, location.protocol);
export const SIGNAL_HTTP = `${tls ? 'https' : 'http'}://${SIGNAL_HOST}`;
export const SIGNAL_WS_PROTOCOL = tls ? 'wss' : 'ws';
