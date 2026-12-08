/** The connection test: which kinds of network path this device can open. Nothing is reported anywhere. */
import { hasPeerConnection } from '../platform/webrtc.ts';

export type RelayKind = 'udp' | 'tcp' | 'tls';

export interface Findings {
  webrtc: boolean;
  online: boolean;
  /** A local-network address was found. */
  local: boolean;
  /** A public address came back over UDP (STUN). */
  udp: boolean;
  /** Per TURN transport: did it work? Missing means no such relay was offered to test. */
  relay: Partial<Record<RelayKind, boolean>>;
}

export interface Row {
  id: 'local' | 'udp' | `turn-${RelayKind}`;
  label: string;
  status: 'works' | 'blocked' | 'not tested';
  note: string;
}

export const STUN_ONLY: RTCIceServer[] = [{ urls: 'stun:stun.cloudflare.com:3478' }];

const urlsOf = (s: RTCIceServer) => [s.urls].flat();

const KIND_OF: Record<RelayKind, (url: string) => boolean> = {
  udp: (u) => /^turn:/i.test(u) && !/transport=tcp/i.test(u),
  tcp: (u) => /^turn:/i.test(u) && /transport=tcp/i.test(u),
  tls: (u) => /^turns:/i.test(u),
};

/** The servers that reach a relay one particular way, keeping their credentials. */
export function relayServers(servers: RTCIceServer[], kind: RelayKind): RTCIceServer[] {
  return servers
    .map((s) => ({ ...s, urls: urlsOf(s).filter(KIND_OF[kind]) }))
    .filter((s) => s.urls.length > 0);
}

/** The kinds of ICE candidate ('host', 'srflx', 'relay') this configuration produces. */
export async function gather(
  config: RTCConfiguration,
  timeoutMs = 6000,
  Pc: typeof RTCPeerConnection = RTCPeerConnection,
): Promise<Set<string>> {
  const found = new Set<string>();
  let pc: RTCPeerConnection | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    pc = new Pc(config);
    const done = new Promise<void>((resolve) => {
      timer = setTimeout(resolve, timeoutMs);
      pc!.onicecandidate = (e) => {
        if (!e.candidate) return resolve();
        const type = e.candidate.type ?? / typ (\w+)/.exec(e.candidate.candidate)?.[1];
        if (type) found.add(type);
      };
    });
    pc.createDataChannel('test');
    await pc.setLocalDescription(await pc.createOffer());
    await done;
  } catch {
    // An unusable server or a locked-down browser: whatever was found so far is the answer.
  } finally {
    clearTimeout(timer);
    pc?.close();
  }
  return found;
}

export async function runTest(servers: RTCIceServer[]): Promise<Findings> {
  const webrtc = hasPeerConnection();
  const online = navigator.onLine;
  const findings: Findings = { webrtc, online, local: false, udp: false, relay: {} };
  if (!webrtc) return findings;
  const direct = await gather({
    iceServers: online ? (servers.length ? servers : STUN_ONLY) : [],
  });
  findings.local = direct.has('host');
  findings.udp = direct.has('srflx');
  if (!online) return findings;
  await Promise.all(
    (['udp', 'tcp', 'tls'] as const).map(async (kind) => {
      const iceServers = relayServers(servers, kind);
      if (!iceServers.length) return;
      const got = await gather({ iceServers, iceTransportPolicy: 'relay' });
      findings.relay[kind] = got.has('relay');
    }),
  );
  return findings;
}

const RELAY_LABEL: Record<RelayKind, string> = {
  udp: 'Relay over UDP',
  tcp: 'Relay over TCP',
  tls: 'Relay over TLS (port 443)',
};

/** The findings in plain words. */
export function rows(f: Findings): Row[] {
  const status = (ok: boolean): Row['status'] => (ok ? 'works' : 'blocked');
  const out: Row[] = [
    f.webrtc
      ? {
          id: 'local',
          label: 'Same network',
          status: status(f.local),
          note: f.local
            ? 'Devices on your Wi-Fi can try to reach this one directly.'
            : 'This browser found no local address to offer.',
        }
      : {
          id: 'local',
          label: 'Direct connections',
          status: 'blocked',
          note: 'This browser can’t connect devices directly.',
        },
  ];
  const tested = f.webrtc && f.online;
  const why = f.online ? 'This browser can’t run this test.' : 'You’re offline.';
  out.push({
    id: 'udp',
    label: 'Direct over the internet (UDP)',
    status: tested ? status(f.udp) : 'not tested',
    note: !tested
      ? why
      : f.udp
        ? 'Your network lets UDP through.'
        : 'Your network seems to block UDP. bloop will try a relay.',
  });
  for (const kind of ['udp', 'tcp', 'tls'] as const) {
    const ok = f.relay[kind];
    out.push({
      id: `turn-${kind}`,
      label: RELAY_LABEL[kind],
      status: ok === undefined ? 'not tested' : status(ok),
      note: !tested
        ? why
        : ok === undefined
          ? 'No relay of this kind is on offer. Relays are only handed out inside a room.'
          : ok
            ? 'The relay answered.'
            : 'Couldn’t reach the relay this way.',
    });
  }
  return out;
}
