/** False in browsers with no WebRTC at all. */
export const hasPeerConnection = () => typeof RTCPeerConnection !== 'undefined';

let warmed = false;

/**
 * The first `RTCPeerConnection` a browser profile makes starts its WebRTC engine, which holds the page
 * for 0.4–0.8 s (Edge, Brave). Paid here, while the person is still reading or typing, it doesn't hold
 * up the join: signaling messages that arrive meanwhile would wait for it.
 */
export function warmWebRtc() {
  if (warmed || !hasPeerConnection()) return;
  warmed = true;
  setTimeout(() => {
    try {
      new RTCPeerConnection().close();
    } catch {
      /* it will be tried again for real, and fail or not then */
    }
  }, 50);
}

/** False where WebRTC is missing, or when the test switch pretends it can't work (relay only). */
export const hasWebRtc = () =>
  hasPeerConnection() &&
  (globalThis as { __bloopForceRelay?: boolean }).__bloopForceRelay !== true;
