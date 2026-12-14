// LAN Boost's micro-app logic against a stand-in computer, on a page with no `crypto.subtle`
// (plain http:// on the Nearby network): keys, uploads (with a busy answer and frames racing
// each other) and downloads (a body split at odd places), all sealed with the real WebAssembly.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { webcrypto } from 'node:crypto';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import * as wasm from '../filelayer/pkg/bloop_file_layer_wasm.js';
import { CHUNK_LEN, Suite } from '../transfer/fileLayer.ts';
import { BoostApi, type Fetch } from './api.ts';
import { downloadFile, readOffer } from './download.ts';
import { boostToken, parseSecret, transferKey } from './keys.ts';
import { memoryStore } from './store.ts';
import { upload } from './upload.ts';
import { FrameReader, prefixed } from './wire.ts';

const SECRET = Uint8Array.from({ length: 16 }, (_, i) => i);
const TOKEN = boostToken(SECRET);

function bytes(n: number, seed: number): Uint8Array {
  const out = new Uint8Array(n);
  for (let i = 0; i < n; i++) out[i] = (i * 31 + seed) & 0xff;
  return out;
}

/** A computer that takes uploads and serves one offer, as `native/boost/server.rs` does. */
function computer(offered: { name: string; data: Uint8Array }[]) {
  const saved = new Map<string, Uint8Array>();
  const uploads = new Map<
    string,
    {
      key: Uint8Array;
      names: string[];
      next: Map<number, number>;
      early: Map<string, Uint8Array>;
      parts: Map<number, Uint8Array[]>;
      openers: Map<number, wasm.FileOpener>;
    }
  >();
  const offerId = '00112233445566778899aabbccddeeff';
  const offerKey = transferKey(SECRET, hexToBytes(offerId));
  let busyOnce = true;
  const fetcher: Fetch = async (url, init) => {
    if ((init?.headers as Record<string, string>)['x-bloop-boost'] !== TOKEN)
      return new Response(null, { status: 401 });
    const parts = url.split('/').slice(2);
    const body = init?.body ? new Uint8Array(init.body as Uint8Array) : new Uint8Array();
    if (parts[0] === 'up' && parts[2] === 'manifest') {
      const key = transferKey(SECRET, hexToBytes(parts[1]!));
      const reader = new wasm.ManifestReader(key);
      const names: string[] = [];
      for (const f of new FrameReader(1 << 22).push(body)) reader.open(f);
      for (let e = reader.nextEntry(); e; e = reader.nextEntry()) names.push(e.path.join('/'));
      expect(reader.isComplete()).toBe(true);
      uploads.set(parts[1]!, {
        key,
        names,
        next: new Map(),
        early: new Map(),
        parts: new Map(),
        openers: new Map(),
      });
      return new Response(null, { status: 204 });
    }
    if (parts[0] === 'up') {
      const up = uploads.get(parts[1]!)!;
      const [file, index] = [Number(parts[2]), Number(parts[3])];
      if (index === 2 && busyOnce) {
        busyOnce = false;
        return new Response(null, { status: 503 });
      }
      up.early.set(`${file}/${index}`, body);
      const opener =
        up.openers.get(file) ?? new wasm.FileOpener(up.key, BigInt(file), new Uint8Array());
      up.openers.set(file, opener);
      for (let i = up.next.get(file) ?? 0; up.early.has(`${file}/${i}`); i++) {
        const plain = opener.open(up.early.get(`${file}/${i}`)!);
        up.early.delete(`${file}/${i}`);
        up.next.set(file, i + 1);
        if (plain) up.parts.set(file, [...(up.parts.get(file) ?? []), plain]);
        else saved.set(up.names[file]!, concat(up.parts.get(file) ?? []));
      }
      return new Response(null, { status: 204 });
    }
    if (parts[0] === 'offer') {
      const writer = new wasm.ManifestWriter(offerKey, Suite.xchacha20Poly1305);
      for (const o of offered) writer.addFile([o.name], BigInt(o.data.length));
      writer.finish();
      const frames = [];
      for (let f = writer.nextFrame(); f; f = writer.nextFrame()) frames.push(f);
      return new Response(prefixed(frames) as BodyInit, {
        headers: { 'x-bloop-transfer': offerId },
      });
    }
    if (parts[0] === 'down') {
      const n = Number(parts[2]);
      const sealer = new wasm.FileSealer(
        offerKey,
        BigInt(n),
        Suite.xchacha20Poly1305,
        new Uint8Array(),
      );
      const data = offered[n]!.data;
      const frames = [];
      for (let at = 0; at < data.length; at += CHUNK_LEN)
        frames.push(sealer.sealChunk(data.subarray(at, at + CHUNK_LEN)));
      frames.push(sealer.finish());
      const whole = prefixed(frames);
      // Split where frames don't end, as a network would.
      const cuts = [0, 3, 7, 1000, 1_048_600, whole.length];
      const stream = new ReadableStream<Uint8Array>({
        start(c) {
          for (let i = 1; i < cuts.length; i++) c.enqueue(whole.slice(cuts[i - 1], cuts[i]));
          c.close();
        },
      });
      return new Response(stream);
    }
    return new Response(null, { status: 404 });
  };
  return { fetcher, saved };
}

function concat(parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

describe('LAN Boost micro-app on an insecure page', () => {
  beforeAll(() => {
    wasm.initSync({
      module: readFileSync(resolve(__dirname, '../filelayer/pkg/bloop_file_layer_wasm_bg.wasm')),
    });
    // What Safari gives a plain http:// page: random numbers, but no crypto.subtle.
    vi.stubGlobal('crypto', {
      getRandomValues: (a: Uint8Array<ArrayBuffer>) => webcrypto.getRandomValues(a),
    });
  });
  afterAll(() => vi.unstubAllGlobals());

  it('has no crypto.subtle to lean on', () => {
    expect(globalThis.crypto.subtle).toBeUndefined();
  });

  it('derives the same keys as the desktop app (native/boost/keys.rs)', () => {
    expect(parseSecret('#AAECAwQFBgcICQoLDA0ODw')).toEqual(SECRET);
    expect(parseSecret('#short')).toBeNull();
    expect(parseSecret('#AAECAwQFBgcICQoLDA0OD+')).toBeNull();
    expect(TOKEN).toBe('b6c07a8064c714ae81a64195f8ac0e469ff54b5e4db58795e4835627a3bc9bd1');
    const id = Uint8Array.from({ length: 16 }, (_, i) => 0xa0 + i);
    expect(bytesToHex(transferKey(SECRET, id))).toBe(
      '4ccc1ed439605feb47f8fb80a1eee82126c009abe9fbb8f922d91f120b507c11',
    );
  });

  it('uploads several files sealed, through a busy answer, and they open whole', async () => {
    const pc = computer([]);
    const files = [
      { name: 'big.mov', data: bytes(3 * CHUNK_LEN + 999, 1) },
      { name: 'empty.txt', data: new Uint8Array() },
      { name: 'note.md', data: bytes(42, 2) },
    ];
    const picked = files.map((f) => ({
      name: f.name,
      size: f.data.length,
      slice: (a: number, b: number) => new Blob([f.data.slice(a, b)]),
    }));
    let sent = 0;
    await upload(new BoostApi(TOKEN, pc.fetcher), wasm, SECRET, picked, (n) => (sent += n));
    for (const f of files) expect(pc.saved.get(f.name)).toEqual(f.data);
    expect(sent).toBe(files.reduce((n, f) => n + f.data.length, 0));
  });

  it('downloads the offered files from a body split mid-frame', async () => {
    const offered = [
      { name: 'a.bin', data: bytes(2 * CHUNK_LEN + 5, 3) },
      { name: 'b.bin', data: bytes(10, 4) },
    ];
    const pc = computer(offered);
    const api = new BoostApi(TOKEN, pc.fetcher);
    const offer = (await readOffer(api, wasm, SECRET))!;
    expect(offer.files.map((f) => [f.path, f.size])).toEqual(
      offered.map((o) => [[o.name], o.data.length]),
    );
    for (const [i, f] of offer.files.entries()) {
      const blob = await downloadFile(api, wasm, offer, f, memoryStore(), () => {});
      expect(new Uint8Array(await blob.arrayBuffer())).toEqual(offered[i]!.data);
    }
  });

  it('refuses a download sealed under another key', async () => {
    const pc = computer([{ name: 'x.bin', data: bytes(100, 5) }]);
    const api = new BoostApi(TOKEN, pc.fetcher);
    const offer = (await readOffer(api, wasm, SECRET))!;
    const wrong = { ...offer, key: transferKey(SECRET, new Uint8Array(16)) };
    await expect(
      downloadFile(api, wasm, wrong, offer.files[0]!, memoryStore(), () => {}),
    ).rejects.toThrow(/didn’t check out/);
  });

  it('says plainly when the link is for another session', async () => {
    const pc = computer([]);
    await expect(new BoostApi('0'.repeat(64), pc.fetcher).hello()).rejects.toThrow(
      /not for this computer/,
    );
  });
});
