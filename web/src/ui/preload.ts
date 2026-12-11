import { warmWebRtc } from '../platform/webrtc.ts';

/**
 * A room is coming (Home, Join, or an invite link during onboarding): fetch its screen and the PAKE
 * wasm, and start WebRTC, while the person is still deciding, so the join itself waits on none of it.
 */
export function preloadRoom() {
  void import('./Room.tsx');
  void import('../lib/pake.ts').then((m) => m.preloadPake());
  warmWebRtc();
}
