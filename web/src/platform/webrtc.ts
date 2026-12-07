/** False where WebRTC is missing, or when the test switch pretends it can't work (relay only). */
export const hasWebRtc = () =>
  typeof RTCPeerConnection !== 'undefined' &&
  (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay !== true;
