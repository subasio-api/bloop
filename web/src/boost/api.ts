/** The computer's Boost API (`desktop/src-tauri/src/native/boost/server.rs`), over plain HTTP. */
import { bytesToHex } from '@noble/hashes/utils.js';

export type Fetch = (url: string, init?: RequestInit) => Promise<Response>;

/** How long to wait before sending a frame again that the computer couldn't take yet. */
const BUSY_WAIT_MS = 150;
/** A frame the computer still can't take after this long means one before it is lost. */
const BUSY_GIVE_UP_MS = 60_000;
/** Tries per request when the network drops it (the Wi-Fi can hiccup). */
const TRIES = 4;

export class BoostError extends Error {
  readonly status?: number;

  constructor(message: string, status?: number) {
    super(message);
    this.status = status;
  }
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export class BoostApi {
  private readonly token: string;
  private readonly fetcher: Fetch;
  private readonly base: string;

  constructor(token: string, fetcher: Fetch = (url, init) => fetch(url, init), base = '') {
    this.token = token;
    this.fetcher = fetcher;
    this.base = base;
  }

  private async call(path: string, init: RequestInit = {}): Promise<Response> {
    const headers = { 'x-bloop-boost': this.token };
    const started = Date.now();
    for (let attempt = 1; ; attempt++) {
      let res: Response;
      try {
        res = await this.fetcher(this.base + path, { ...init, headers, cache: 'no-store' });
      } catch (e) {
        if (attempt >= TRIES) throw new BoostError(`The computer can't be reached (${String(e)}).`);
        await sleep(250 * attempt);
        continue;
      }
      if (res.status === 503) {
        if (Date.now() - started > BUSY_GIVE_UP_MS)
          throw new BoostError('The computer stayed busy for too long.', 503);
        await sleep(BUSY_WAIT_MS);
        attempt = 0;
        continue;
      }
      if (res.status === 401)
        throw new BoostError(
          'This link is not for this computer’s Boost, or Boost was restarted. Scan the new code.',
          401,
        );
      return res;
    }
  }

  private async ok(path: string, init?: RequestInit): Promise<Response> {
    const res = await this.call(path, init);
    if (!res.ok) throw new BoostError(failure(res.status), res.status);
    return res;
  }

  async hello(): Promise<void> {
    await this.ok('/api/hello');
  }

  async putManifest(id: Uint8Array, body: Uint8Array): Promise<void> {
    await this.ok(`/api/up/${bytesToHex(id)}/manifest`, { method: 'PUT', body: body as BodyInit });
  }

  async putFrame(id: Uint8Array, file: number, index: number, frame: Uint8Array): Promise<void> {
    await this.ok(`/api/up/${bytesToHex(id)}/${file}/${index}`, {
      method: 'PUT',
      body: frame as BodyInit,
    });
  }

  /** The current offer: its id (hex) and sealed manifest, or null if nothing is offered. */
  async offer(): Promise<{ id: string; manifest: Uint8Array } | null> {
    const res = await this.ok('/api/offer');
    if (res.status === 204) return null;
    const id = res.headers.get('x-bloop-transfer') ?? '';
    if (!/^[0-9a-f]{32}$/.test(id)) throw new BoostError('The computer’s offer is damaged.');
    return { id, manifest: new Uint8Array(await res.arrayBuffer()) };
  }

  /** File `file` of offer `id`, as a stream of length-prefixed sealed frames. */
  async down(id: string, file: number): Promise<ReadableStream<Uint8Array>> {
    const res = await this.ok(`/api/down/${id}/${file}`);
    if (!res.body) throw new BoostError('This browser can’t read the file as it arrives.');
    return res.body;
  }
}

function failure(status: number): string {
  if (status === 410)
    return 'A piece didn’t check out, so the computer threw the file away. Try again.';
  if (status === 400) return 'A piece didn’t check out, so the computer refused it.';
  if (status === 404)
    return 'The computer doesn’t have that any more. Boost may have been restarted.';
  return `The computer answered ${status}.`;
}
