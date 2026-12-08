/** False in browsers with no WebRTC at all. */
export const hasPeerConnection = () => typeof RTCPeerConnection !== 'undefined';

/** False where WebRTC is missing, or when the test switch pretends it can't work (relay only). */
export const hasWebRtc = () =>
  hasPeerConnection() &&
  (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay !== true;
