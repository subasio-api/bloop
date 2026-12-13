/** Names that only track where a click came from. Anything not listed here, or `utm_*`, is left alone. */
const TRACKING = new Set([
  'fbclid',
  'gclid',
  'dclid',
  'gbraid',
  'wbraid',
  'msclkid',
  'yclid',
  'twclid',
  'ttclid',
  'li_fat_id',
  'igshid',
  'igsh',
  'mc_cid',
  'mc_eid',
  '_hsenc',
  '_hsmi',
  'mkt_tok',
  'vero_id',
  'oly_anon_id',
  'oly_enc_id',
  '_openstat',
  'wickedid',
  'si_source',
]);

/**
 * A link that is signed: the signature covers the whole query, so changing anything breaks it.
 * Such a link is returned untouched.
 */
const SIGNED = /^(sig|signature|x-amz-signature|x-goog-signature|hmac|token|expires|policy|key-pair-id|se|sv|sp)$/i;

export const isTracking = (name: string): boolean => {
  const n = name.toLowerCase();
  return n.startsWith('utm_') || TRACKING.has(n);
};

const nameOf = (pair: string): string => {
  const raw = pair.split('=')[0];
  try {
    return decodeURIComponent(raw.replace(/\+/g, ' '));
  } catch {
    return raw;
  }
};

export interface CleanedLink {
  /** The link as it should be sent. */
  url: string;
  /** The site it goes to, so the person sees where it leads. */
  domain: string;
  /** The names of the parameters taken out. */
  removed: string[];
  /** True when the link was left alone because it is signed. */
  signed: boolean;
}

/** Cleans one web link, or returns undefined if it is not an http(s) link. Kept parts stay byte for byte. */
export function cleanLink(link: string): CleanedLink | undefined {
  let u: URL;
  try {
    u = new URL(link);
  } catch {
    return undefined;
  }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return undefined;
  const q = link.indexOf('?');
  if (q < 0) return { url: link, domain: u.hostname, removed: [], signed: false };
  const hash = link.indexOf('#', q);
  const query = link.slice(q + 1, hash < 0 ? undefined : hash);
  const tail = hash < 0 ? '' : link.slice(hash);
  const pairs = query.split('&').filter((p) => p !== '');
  if (pairs.some((p) => SIGNED.test(nameOf(p)))) {
    return { url: link, domain: u.hostname, removed: [], signed: true };
  }
  const kept = pairs.filter((p) => !isTracking(nameOf(p)));
  const removed = pairs.filter((p) => isTracking(nameOf(p))).map(nameOf);
  if (!removed.length) return { url: link, domain: u.hostname, removed, signed: false };
  const url = link.slice(0, q) + (kept.length ? `?${kept.join('&')}` : '') + tail;
  return { url, domain: u.hostname, removed, signed: false };
}

const LINK = /https?:\/\/[^\s<>"']+/gi;
/** Trailing marks that belong to the sentence, not the link. */
const TRAILING = /[.,;:!?)\]}]+$/;

/** Cleans every link inside a piece of text. */
export function cleanLinksIn(text: string): { text: string; links: CleanedLink[] } {
  const links: CleanedLink[] = [];
  const out = text.replace(LINK, (match) => {
    const end = TRAILING.exec(match)?.[0] ?? '';
    const bare = end ? match.slice(0, -end.length) : match;
    const c = cleanLink(bare);
    if (!c) return match;
    links.push(c);
    return c.url + end;
  });
  return { text: out, links };
}
