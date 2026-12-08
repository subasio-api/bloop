/** What this device and browser are. The only place that reads the user agent. */

export type Kind = 'iphone' | 'ipad' | 'android' | 'mac' | 'windows' | 'linux' | 'other';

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

/** The browser and system as they describe themselves, for reports a person pastes. */
export function browserInfo() {
  const nav = typeof navigator === 'undefined' ? undefined : navigator;
  return { ua: nav?.userAgent ?? 'unknown', platform: nav?.platform ?? 'unknown' };
}
