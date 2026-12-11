import { warmWebRtc } from '../platform/webrtc.ts';

/**
 * A room is coming (Home, Join, or an invite link during onboarding): fetch its screen, the Nostr
 * signaling it opens first (loaded lazily, two module levels deep) and the PAKE wasm, and start WebRTC,
 * while the person is still deciding, so the join itself waits on none of it.
 */
export function preloadRoom() {
  void import('./Room.tsx');
  void import('../transport/nostr/socket.ts');
  void import('../lib/pake.ts').then((m) => m.preloadPake());
  warmWebRtc();
}
