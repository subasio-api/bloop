/** Which path a connection took, in plain words. Pure so it can be tested without a browser. */
export type Route = 'local' | 'internet' | 'relay' | 'tor' | 'slow';

type CandidateType = 'host' | 'srflx' | 'prflx' | 'relay' | undefined;

/** Both ends on host candidates means the same network. A TURN candidate on either end means a relay. */
export function routeOf(local: CandidateType, remote: CandidateType): Route {
  if (local === 'relay' || remote === 'relay') return 'relay';
  if (local === 'host' && remote === 'host') return 'local';
  return 'internet';
}

/** A relay is only "slow" once the direct path has been tried and failed, so nothing better is coming. */
export function relayRoute(directFailed: boolean): Route {
  return directFailed ? 'slow' : 'relay';
}

export const ROUTE_LABEL: Record<Route, string> = {
  local: 'Nearby',
  internet: 'Direct',
  relay: 'Relay',
  tor: 'Tor',
  slow: 'Slow route',
};

export const ROUTE_EXPLAIN: Record<Route, string> = {
  local:
    'Your devices are on the same network, so files go straight between them. Nothing leaves your network, and it is all end-to-end encrypted.',
  internet:
    'Your devices found each other over the internet and send files straight to each other. Everything is end-to-end encrypted.',
  relay:
    'Encrypted data is passing through a relay: bloop starts there and moves to a direct path as soon as one opens. The relay only sees scrambled bytes and cannot read your files.',
  tor: 'Your files travel over Tor, which hides both your addresses. It is slower, and it is all end-to-end encrypted.',
  slow: 'No direct path opened, so encrypted data keeps going through a relay. It works, but it is slower, and the relay only sees scrambled bytes. In the same place as a computer with the bloop app? Boost speed links a phone straight to it over the computer’s own Wi-Fi.',
};
