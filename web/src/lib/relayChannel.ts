/**
 * Encrypted relay through the room's Durable Object: every session starts on it and falls back to it.
 * The server only ever sees: who it is for, which channel, and AES-GCM ciphertext.
 */

/** Largest plaintext piece sent in one relay frame (spec: 256 KB or less). */
export const RELAY_CHUNK = 252 * 1024;
const IV = 12;
/** Bytes a relay frame adds to its plaintext: 1 channel + IV + 16 GCM tag. */
export const FRAME_OVERHEAD = 1 + IV + 16;

export type ChannelId = 0 | 1; // 0 = ctrl (JSON), 1 = data (file bytes)

/** Wire format to the server: [idLen][peer id utf8][frame]. Frame: [channel][iv 12][ciphertext+tag]. */
export function wrap(peerId: string, frame: Uint8Array): Uint8Array<ArrayBuffer> {
  const id = new TextEncoder().encode(peerId);
  const out = new Uint8Array(1 + id.length + frame.length);
  out[0] = id.length;
  out.set(id, 1);
  out.set(frame, 1 + id.length);
  return out;
}

export function unwrap(buf: Uint8Array): { peerId: string; frame: Uint8Array } | null {
  const n = buf[0];
  if (buf.length < 1 + n + 1 + IV + 16) return null;
  return {
    peerId: new TextDecoder().decode(buf.subarray(1, 1 + n)),
    frame: buf.subarray(1 + n),
  };
}

/** The channel byte is authenticated, so a frame can't be replayed onto the other channel. */
export async function sealFrame(key: CryptoKey, ch: ChannelId, bytes: Uint8Array): Promise<Uint8Array> {
  const iv = crypto.getRandomValues(new Uint8Array(IV));
  const ct = new Uint8Array(
    await crypto.subtle.encrypt(
      { name: 'AES-GCM', iv, additionalData: Uint8Array.of(ch) },
      key,
      bytes as BufferSource,
    ),
  );
  const out = new Uint8Array(1 + IV + ct.length);
  out[0] = ch;
  out.set(iv, 1);
  out.set(ct, 1 + IV);
  return out;
}

/** Throws on tampered or foreign ciphertext. */
export async function openFrame(
  key: CryptoKey,
  frame: Uint8Array,
): Promise<{ ch: ChannelId; bytes: Uint8Array }> {
  const ch = frame[0];
  if (ch !== 0 && ch !== 1) throw new Error('bad channel');
  const pt = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: frame.slice(1, 1 + IV), additionalData: Uint8Array.of(ch) },
    key,
    frame.slice(1 + IV),
  );
  return { ch, bytes: new Uint8Array(pt) };
}

type Handler = ((e: { data: never }) => void) | null;

/** Just enough of RTCDataChannel for Peer and the send loop: it lets the same code run over the relay. */
export class RelayChannel {
  readyState: 'open' | 'closed' = 'open';
  binaryType = 'arraybuffer';
  bufferedAmountLowThreshold = 0;
  /** Bytes still being sealed. */
  private sealing = 0;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onmessage: Handler = null;
  private listeners = new Map<string, Set<() => void>>();
  /** Frames are sealed and sent strictly in order. */
  private tail: Promise<unknown> = Promise.resolve();

  constructor(
    private id: ChannelId,
    private put: (frame: Uint8Array) => void,
    private key: () => CryptoKey,
    /** Bytes the socket underneath hasn't sent yet, so a slow network holds the sender back. */
    private backlog: () => number = () => 0,
    /** In the app this runs in a worker. */
    private seal: typeof sealFrame = sealFrame,
  ) {}

  get bufferedAmount() {
    return this.sealing + this.backlog();
  }

  send(data: string | Uint8Array) {
    if (this.readyState !== 'open') return;
    const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
    // Read now: sealing may hand the buffer to a worker.
    const { length } = bytes;
    this.sealing += length;
    // Sealing starts at once; only the sending waits its turn.
    const sealed = this.seal(this.key(), this.id, bytes);
    this.tail = this.tail.then(async () => {
      this.put(await sealed);
      this.sealing -= length;
      if (this.bufferedAmount <= this.bufferedAmountLowThreshold) this.emit('bufferedamountlow');
    });
  }

  /** Called with the decrypted bytes of an incoming frame. */
  receive(bytes: Uint8Array) {
    const data = this.id === 0 ? new TextDecoder().decode(bytes) : bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length);
    this.onmessage?.({ data: data as never });
  }

  addEventListener(type: string, f: () => void) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(f);
  }
  removeEventListener(type: string, f: () => void) {
    this.listeners.get(type)?.delete(f);
  }
  private emit(type: string) {
    for (const f of [...(this.listeners.get(type) ?? [])]) f();
  }

  close() {
    if (this.readyState === 'closed') return;
    this.readyState = 'closed';
    this.emit('close');
    this.onclose?.();
  }
}
