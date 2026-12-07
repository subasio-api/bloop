/**
 * What happened while connecting, for "Copy debug info". It holds event names and WebRTC states only:
 * never room words, tokens, keys, names or IP addresses.
 */

const MAX_EVENTS = 200;

/** `host`, `mDNS` (a hidden local address ending in .local), `srflx`, `prflx` or `relay`, plus UDP/TCP. */
export function candidateKind(candidate: string): string {
  const f = candidate.trim().split(/\s+/);
  const type = f[f.indexOf('typ') + 1] ?? '?';
  const kind = type === 'host' && f[4]?.endsWith('.local') ? 'mDNS' : type;
  return `${kind}/${(f[2] ?? '?').toLowerCase()}`;
}

export class ConnectionLog {
  private events: string[] = [];
  private readonly started: number;

  constructor(private now: () => number = () => Date.now()) {
    this.started = now();
  }

  add(event: string) {
    const at = ((this.now() - this.started) / 1000).toFixed(1);
    this.events.push(`+${at}s ${event}`);
    if (this.events.length > MAX_EVENTS) this.events.shift();
  }

  lines(): readonly string[] {
    return this.events;
  }
}

export interface PeerReport {
  /** The first few characters of the random signaling id. */
  id: string;
  state: string;
  initiator: boolean;
  held: boolean;
  pc?: { connection: string; ice: string; gathering: string; dtls: string };
  local: string[];
  remote: string[];
  /** The candidate kinds of the pair in use, once connected. */
  pair?: string;
  relay: string;
}

export interface Report {
  browser: string;
  page: string;
  signaling: string;
  role: 'host' | 'guest';
  waiting: boolean;
  peers: PeerReport[];
  log: readonly string[];
}

/** "2× mDNS/udp, srflx/udp", or "none". */
function tally(kinds: string[]): string {
  const counts = new Map<string, number>();
  for (const k of kinds) counts.set(k, (counts.get(k) ?? 0) + 1);
  return [...counts].map(([k, n]) => (n > 1 ? `${n}× ${k}` : k)).join(', ') || 'none';
}

const peerLines = (p: PeerReport) => [
  `peer ${p.id}: ${p.state}, ${p.initiator ? 'we offer' : 'they offer'}${p.held ? ', held for approval' : ''}`,
  p.pc
    ? `  connection ${p.pc.connection}, ice ${p.pc.ice}, gathering ${p.pc.gathering}, dtls ${p.pc.dtls}`
    : '  no WebRTC connection',
  `  local candidates: ${tally(p.local)}`,
  `  remote candidates: ${tally(p.remote)}`,
  `  selected pair: ${p.pair ?? 'none'}`,
  `  relay: ${p.relay}`,
];

export function formatReport(r: Report): string {
  return [
    'bloop connection report',
    `browser: ${r.browser}`,
    `page: ${r.page}`,
    `signaling: ${r.signaling}`,
    `role: ${r.role}${r.waiting ? ', waiting to be let in' : ''}`,
    ...(r.peers.length ? r.peers.flatMap(peerLines) : ['peers: none']),
    'events:',
    ...r.log.map((l) => `  ${l}`),
  ].join('\n');
}
