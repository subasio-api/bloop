// Test helper (used only by the room tests): devices on one shared relay.
import type { ServerMsg } from '@bloop/shared';
import type { HostMemory, HostState } from './keeper.ts';
import { DeviceRoom, type Envelope } from './room.ts';

/** A host's memory kept in a variable, as `storedHostMemory` keeps it on the device. */
export function memoryHostMemory(): HostMemory {
  let s: HostState | undefined;
  return {
    load: () => (s ? { ...s, approved: [...s.approved] } : undefined),
    save: (next) => (s = { ...next, approved: [...next.approved] }),
  };
}

export interface Dev {
  id: string;
  pubkey: string;
  online: boolean;
  room: DeviceRoom;
  memory: HostMemory;
  got: ServerMsg[];
  sent: Envelope[];
  token(): string;
  last<T extends ServerMsg['t']>(t: T): Extract<ServerMsg, { t: T }> | undefined;
}

/** Every published envelope reaches everyone else online, in order. */
export function net() {
  const devices: Dev[] = [];
  const queue: { e: Envelope; pubkey: string }[] = [];
  let busy = false;
  let now = 1_000_000;
  /** Times a host's spoken words changed (three wrong codes). */
  let changes = 0;
  const flush = () => {
    if (busy) return;
    busy = true;
    while (queue.length) {
      const { e, pubkey } = queue.shift()!;
      for (const d of devices) if (d.online && d.pubkey !== pubkey) d.room.receive(e, pubkey, now);
    }
    busy = false;
  };
  const join = (
    id: string,
    query: Record<string, string>,
    pubkey = `pk-${id}`,
    memory = memoryHostMemory(),
  ): Dev => {
    const d: Dev = {
      id,
      pubkey,
      online: true,
      memory,
      got: [],
      sent: [],
      room: undefined as unknown as DeviceRoom,
      token: () => d.last('host')!.token,
      last: (t) => d.got.filter((m) => m.t === t).at(-1) as never,
    };
    d.room = new DeviceRoom(
      id,
      {
        toApp: (m) => d.got.push(m),
        wordsChanged: () => changes++,
        publish: (e) => {
          d.sent.push(e);
          if (d.online) queue.push({ e, pubkey: d.pubkey });
          flush();
        },
      },
      () => memory,
    );
    devices.push(d);
    d.room.start(query, now);
    return d;
  };
  return {
    join,
    devices,
    get changes() {
      return changes;
    },
    now: () => now,
    /** An envelope from outside any device (someone forging one with the room key). */
    inject(e: Envelope, pubkey: string) {
      queue.push({ e, pubkey });
      flush();
    },
    advance(ms: number) {
      now += ms;
      for (const d of devices) if (d.online) d.room.tick(now);
    },
  };
}

export const types = (msgs: ServerMsg[]) => msgs.map((m) => m.t);
