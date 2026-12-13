/**
 * Settings > Connection test > full self-test. Two ends in this page meet in a private room on the real
 * server and do what two devices do: key exchange, an encrypted file over the relay, then a direct
 * link and the file again. The server sees a random room name and ciphertext.
 */
import { b64, open, seal, signalKey, unb64 } from '../lib/crypto.ts';
import { startPake } from '../lib/pake.ts';
import { DATA_OVERHEAD } from '../lib/appCrypto.ts';
import {
  FRAME_OVERHEAD,
  RELAY_CHUNK,
  RelayChannel,
  openFrame,
  sealFrame,
} from '../lib/relayChannel.ts';
import { PUBLIC_STUN } from '../lib/publicStun.ts';
import type { RoomCode } from '@bloop/shared';
import type { RelayCard } from '../transport/iroh/irohRelays.ts';
import { storage } from '../lib/storage.ts';
import { audioState, soundSettings } from '../lib/sound.ts';
import { chunkSize } from '../lib/transfer.ts';
import { Direct } from '../transport/direct.ts';
import { selectedPair } from '../transport/pair.ts';
import type { Pipes } from '../transport/link.ts';
import { hasWebRtc } from '../platform/webrtc.ts';
import type { StoreKind } from '../platform/stores/backend.ts';
import { End } from './ends.ts';
import type { Step } from './steps.ts';
import { drain, makeTestFile, speed, transferTest, type TestFile } from './testFile.ts';

const STORES: Record<StoreKind, string> = {
  opfs: 'Received files go to this browser’s disk storage.',
  idb: 'Received files go to this browser’s database.',
  memory: 'This browser offers no storage, so only small files (under 256 MB) can be received.',
};

const ENCODER = new TextEncoder();

export function selfTest() {
  const room = `selftest-${crypto.randomUUID()}`;
  // Whole code to every backend; Nostr derives its topic and key from both parts.
  const code: RoomCode = { nameplate: room, password: b64(crypto.getRandomValues(new Uint8Array(12))) };
  let a: End | undefined;
  let b: End | undefined;
  let keys: [CryptoKey, CryptoKey];
  let file: Promise<TestFile> | undefined;
  const testFile = () => (file ??= makeTestFile());
  const links: Direct[] = [];
  let pipes: Pipes;
  let received: (frame: ArrayBuffer) => void = () => {};

  async function reach() {
    a = new End(code, 'create');
    await a.next('peers');
    b = new End(code, 'join');
    // As in a room, the one who was there first starts the handshake once it hears the newcomer: the
    // newcomer subscribes before it says hello, so it is listening then. Its own "peers" comes as its
    // socket opens, maybe before a relay has its subscription, and room messages are live only.
    await Promise.all([b.next('peers'), a.next('join')]);
    return 'Both ends are in a private test room.';
  }

  async function pair() {
    const context = `bloop/selftest/${room}`;
    const password = b64(crypto.getRandomValues(new Uint8Array(12)));
    const [pa, pb] = await Promise.all([
      startPake(password, context),
      startPake(password, context),
    ]);
    const message = (to: End, from: End, m: Uint8Array) =>
      new Promise<Uint8Array>((resolve) => {
        to.onRelay = (d) => d.k === 'pake' && resolve(unb64(d.m));
        from.relay(to, { k: 'pake', m: b64(m) });
      });
    const atB = await message(b!, a!, pa.message());
    const atA = await message(a!, b!, pb.message());
    keys = [await signalKey(pa.finish(atA)), await signalKey(pb.finish(atB))];
    pa.free();
    pb.free();
    await open(keys[1], await seal(keys[0], 'bloop'));
    await meetOnRelays();
    return 'Both ends agreed on an encryption key.';
  }

  /** Each end tells the other, sealed, where it listens on an iroh relay (as a room does). */
  async function meetOnRelays() {
    const ends = [a!, b!];
    await Promise.all(
      ends.map((from, i) => {
        const to = ends[1 - i];
        const card = from.card;
        // No iroh relay configured: nothing to tell.
        if (!card) return;
        return new Promise<void>((resolve) => {
          const previous = to.onRelay;
          to.onRelay = (d) => {
            if (d.k !== 'card') return previous(d);
            void open<RelayCard>(keys[1 - i], d.box).then((c) => (to.meet(from, c), resolve()));
          };
          void seal(keys[i], card).then((box) => from.relay(to, { k: 'card', box }));
        });
      }),
    );
  }

  async function saving() {
    const kind = await storage.kind();
    const probe = `selftest-${crypto.randomUUID()}`;
    try {
      await storage.write(probe, 0, ENCODER.encode('bloop'));
      const back = await (await storage.file(probe)).text();
      if (back !== 'bloop') throw new Error('What was stored came back different.');
    } finally {
      await storage.remove(probe);
    }
    return STORES[kind];
  }

  async function relayFile() {
    const f = await testFile();
    const from = Date.now();
    await transferTest(f, RELAY_CHUNK - DATA_OVERHEAD, (receive) => {
      const channel = new RelayChannel(
        1,
        (frame) => a!.frame(b!, frame),
        () => keys[0],
        () => a!.backlogTo(b!),
      );
      let opening: Promise<unknown> = Promise.resolve();
      b!.onFrame = (frame) => {
        opening = opening.then(async () => receive((await openFrame(keys[1], frame)).bytes));
      };
      return async (bytes) => {
        await drain(() => channel.bufferedAmount);
        channel.send(bytes);
      };
    });
    return speed(Date.now() - from);
  }

  async function directLink() {
    if (!hasWebRtc())
      throw new Error('This browser can’t connect devices directly. bloop uses the relay instead.');
    const iceServers = PUBLIC_STUN;

    const ends = [a!, b!];
    const up = [0, 1].map((i) => {
      const [me, other] = [ends[i], ends[1 - i]];
      return new Promise<Pipes>((resolve) => {
        const sealed = async (k: 'sdp' | 'ice', value: unknown) =>
          me.relay(other, { k, box: await seal(keys[i], value) });
        links[i] = new Direct(
          iceServers,
          {
            offers: i === 0,
            sendSdp: (pc) => sealed('sdp', pc.localDescription),
            sendCandidate: (c) => void sealed('ice', c.toJSON()),
            onUp: (p) => p && resolve(p),
            onDown: () => {},
            onCtrl: () => {},
            onData: (bytes) => received(bytes),
            note: () => {},
          },
          false,
        );
      });
    });
    ends.forEach((me, i) => {
      let handling: Promise<unknown> = Promise.resolve();
      me.onRelay = (d) => {
        if (d.k !== 'sdp' && d.k !== 'ice') return;
        handling = handling.then(async () => {
          const value = await open<RTCSessionDescriptionInit & RTCIceCandidateInit>(keys[i], d.box);
          if (d.k === 'sdp') await links[i].accept(value);
          else await links[i].addCandidate(value);
        });
      };
    });
    await links[0].offer();
    pipes = (await Promise.all(up))[0];
    const path = await selectedPair(links[0].pc);
    return path ? `Connected (${path.local} to ${path.remote}).` : 'Connected.';
  }

  async function directFile() {
    const f = await testFile();
    const size = chunkSize(links[0].pc.sctp?.maxMessageSize) - FRAME_OVERHEAD;
    const from = Date.now();
    await transferTest(f, size, (receive) => {
      let opening: Promise<unknown> = Promise.resolve();
      received = (frame) => {
        opening = opening.then(async () =>
          receive((await openFrame(keys[1], new Uint8Array(frame))).bytes),
        );
      };
      return async (bytes) => {
        await drain(() => pipes.data.bufferedAmount);
        pipes.data.send((await sealFrame(keys[0], 1, bytes)) as never);
      };
    });
    return speed(Date.now() - from);
  }

  async function sound() {
    const state = await audioState();
    if (state !== 'running')
      throw new Error(`The browser is holding sound back (${state}). Tap Test sound in Settings.`);
    return 'bloop can play its sounds.';
  }

  const steps: Step[] = [
    {
      id: 'server',
      label: 'Reach the signaling network',
      timeoutMs: 8000,
      late: 'Nothing answered (the bloop server and Nostr relays). Check your internet, or try a phone hotspot.',
      run: reach,
    },
    {
      id: 'key',
      label: 'Encryption key exchange',
      needs: ['server'],
      timeoutMs: 10_000,
      late: 'The two ends never agreed on a key.',
      run: pair,
    },
    {
      id: 'storage',
      label: 'Saving files on this device',
      timeoutMs: 10_000,
      late: 'This browser’s storage didn’t answer.',
      run: saving,
    },
    {
      id: 'relay',
      label: '5 MB through the encrypted relay',
      needs: ['key', 'storage'],
      timeoutMs: 60_000,
      late: 'The file didn’t get through the relay within a minute.',
      run: relayFile,
    },
    {
      id: 'direct',
      label: 'Open a direct link',
      needs: ['key'],
      timeoutMs: 12_000,
      late: 'No direct link. A privacy setting, VPN or firewall may block it; bloop uses the relay.',
      run: directLink,
    },
    {
      id: 'direct-file',
      label: '5 MB over the direct link',
      needs: ['direct', 'storage'],
      timeoutMs: 60_000,
      late: 'The file didn’t get through the direct link within a minute.',
      run: directFile,
    },
    {
      id: 'sound',
      label: 'Sound',
      timeoutMs: 5000,
      late: 'The browser never started sound. Tap Test sound in Settings.',
      skip: () => (soundSettings().on ? undefined : 'Sound is switched off in Settings.'),
      run: sound,
    },
  ];

  return {
    steps,
    close() {
      links.forEach((l) => l.close());
      a?.close();
      b?.close();
    },
  };
}
