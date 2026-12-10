// Account-free public STUN servers: the only helpers WebRTC asks to learn its own address. They see
// a device's address and nothing else (no room, no names, no content). Nothing here needs a login.
// Several, from different operators, so one being down or blocked never stops direct connections.

export const PUBLIC_STUN: RTCIceServer[] = [
  { urls: 'stun:stun.l.google.com:19302' },
  { urls: 'stun:stun.nextcloud.com:443' },
  { urls: 'stun:stun.stunprotocol.org:3478' },
];
