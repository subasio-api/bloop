// One box for anything someone pastes, types or scans to connect: a room code (`tiger-42-moon`), a
// pairing code (`7-acorn-amber`), a pairing QR code (`BLOOP1…`), a link to a room
// (`https://bloop-ed3.pages.dev/r/42#tiger-moon.<secret>`, also the `index.html#/r/…` form of a copy
// opened from disk) or a device link code (`bloop-link:…`). It only reads text with the existing
// parsers; nothing is sent anywhere.
import { codeFromLocation, parseCode as parseRoomCode, type RoomCode } from '@bloop/shared';
import { parseLinkCode } from './people.ts';
import { parseCode as parsePairCode, QR_PREFIX, type PairCode } from './pairing/code.ts';

export type ConnectCode =
  /** Join a room. `link` when it came from a link (which may carry the room's secret). */
  | { kind: 'room'; code: RoomCode; from: 'code' | 'link' }
  /** Pair with a person by their spoken code. */
  | { kind: 'pair-code'; code: PairCode }
  /** Pair with a person by the text of their QR code. */
  | { kind: 'pair-qr'; payload: string }
  /** Link one of your own devices. */
  | { kind: 'link-device'; key: string; nonce: string };

/** What `input` is, or undefined if it is none of them. Room and pairing codes can't be confused:
 *  a room code has its number in the middle, a pairing code puts it first. */
export function readConnectCode(input: string): ConnectCode | undefined {
  const text = input.trim();
  if (!text) return undefined;
  if (text.toUpperCase().startsWith(QR_PREFIX)) return { kind: 'pair-qr', payload: text };
  const device = parseLinkCode(text);
  if (device) return { kind: 'link-device', ...device };
  const linked = roomFromLink(text);
  if (linked) return { kind: 'room', code: linked, from: 'link' };
  // Anything shaped like a link stops here: a broken link must not be read as a typed code.
  if (looksLikeLink(text)) return undefined;
  const room = parseRoomCode(text);
  if (room) return { kind: 'room', code: room, from: 'code' };
  const pair = parsePairCode(text);
  return pair && { kind: 'pair-code', code: pair };
}

const looksLikeLink = (t: string) => /^[a-z][a-z0-9+.-]*:\/\//i.test(t) || /[/#]r\//.test(t);

/** A room link, with or without `https://`, or a disk copy's `…index.html#/r/42#words.secret`. */
function roomFromLink(text: string): RoomCode | undefined {
  for (const candidate of [text, `https://${text}`]) {
    let url: URL;
    try {
      url = new URL(candidate);
    } catch {
      continue;
    }
    const code = codeFromLocation(url.pathname, url.hash) ?? fromHashRoute(url.hash);
    if (code) return code;
  }
  return undefined;
}

function fromHashRoute(hash: string): RoomCode | null {
  const route = hash.slice(1);
  if (!route.startsWith('/r/')) return null;
  const secret = route.indexOf('#');
  if (secret < 0) return null;
  return codeFromLocation(route.slice(0, secret), route.slice(secret));
}
