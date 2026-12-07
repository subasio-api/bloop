import { signalTls } from './csp.ts';

export type Kind = 'iphone' | 'ipad' | 'android' | 'mac' | 'windows' | 'linux' | 'other';

/** Signaling server host. In dev it's this page's own host (Vite proxies it); in production set VITE_SIGNAL_HOST. */
const configured: string | undefined = import.meta.env.VITE_SIGNAL_HOST || undefined;
export const SIGNAL_HOST: string = configured ?? location.host;
const tls = signalTls(configured, location.protocol);
export const SIGNAL_HTTP = `${tls ? 'https' : 'http'}://${SIGNAL_HOST}`;
export const SIGNAL_WS_PROTOCOL = tls ? 'wss' : 'ws';

export function deviceKind(ua = navigator.userAgent): Kind {
  if (/iPhone|iPod/.test(ua)) return 'iphone';
  // iPadOS reports itself as a Mac; touch support gives it away.
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 'ipad';
  if (/Android/.test(ua)) return 'android';
  if (/Macintosh/.test(ua)) return 'mac';
  if (/Windows/.test(ua)) return 'windows';
  if (/Linux|CrOS/.test(ua)) return 'linux';
  return 'other';
}

export const KIND_NAMES: Record<Kind, string> = {
  iphone: 'iPhone',
  ipad: 'iPad',
  android: 'Android',
  mac: 'Mac',
  windows: 'Windows PC',
  linux: 'Linux PC',
  other: 'Device',
};

export const isIOS = (k: Kind) => k === 'iphone' || k === 'ipad';

/** Running as an installed app (Home Screen or app window), not in a browser tab. */
export const isInstalled = () =>
  (navigator as Navigator & { standalone?: boolean }).standalone === true ||
  matchMedia('(display-mode: standalone)').matches;
