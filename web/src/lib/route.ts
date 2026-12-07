/** Which path a connection took, in plain words. Pure so it can be tested without a browser. */
export type Route = 'local' | 'internet' | 'relay';

type CandidateType = 'host' | 'srflx' | 'prflx' | 'relay' | undefined;

/** Both ends on host candidates means the same network. A TURN candidate on either end means a relay. */
export function routeOf(local: CandidateType, remote: CandidateType): Route {
  if (local === 'relay' || remote === 'relay') return 'relay';
  if (local === 'host' && remote === 'host') return 'local';
  return 'internet';
}

export const ROUTE_LABEL: Record<Route, string> = {
  local: 'Direct · Local',
  internet: 'Direct · Internet',
  relay: 'Encrypted relay',
};

export const ROUTE_EXPLAIN: Record<Route, string> = {
  local:
    'Your devices are on the same network, so files go straight between them. Nothing leaves your network, and it is all end-to-end encrypted.',
  internet:
    'Your devices found each other over the internet and send files straight to each other. Everything is end-to-end encrypted.',
  relay:
    'Encrypted data is passing through a relay: bloop starts there and moves to a direct path as soon as one opens (some networks never allow it). The relay only sees scrambled bytes and cannot read your files. Turn on "Direct only" in Settings to refuse relays.',
};
