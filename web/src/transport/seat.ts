/**
 * A tab's place in a room, so that reloading (or, for the host, closing and reopening the window)
 * keeps it: the signaling id the host approved, and the host's own token. Web Locks keep two tabs
 * from sitting in the same place at once.
 */

const ID_KEY = 'bloop-seat:';
const HOST_KEY = 'bloop-host:';
/** A reloaded page may start before its old self has let go. */
const HANDOVER_MS = 1000;

export interface Seat {
  id: string;
  /** Offered to the server, which decides whether it is still the host's. */
  hostToken?: string;
  keepHostToken(token: string): void;
  /** Turned away: the next visit is a new arrival. */
  forget(): void;
  release(): void;
}

type Release = () => void;

/** Holds a lock until released. Resolves with `null` if another tab has it. */
function claim(name: string): Promise<Release | null> {
  // No Web Locks (an insecure context): nothing to arbitrate with.
  if (!navigator.locks) return Promise.resolve(() => {});
  return new Promise((resolve) => {
    navigator.locks
      .request(
        name,
        { signal: AbortSignal.timeout(HANDOVER_MS) },
        () => new Promise<void>((release) => resolve(() => release())),
      )
      .catch(() => resolve(null));
  });
}

function read(storage: () => Storage, key: string): string | undefined {
  try {
    return storage().getItem(key) ?? undefined;
  } catch {
    return undefined;
  }
}

function write(storage: () => Storage, key: string, value: string | null) {
  try {
    if (value === null) storage().removeItem(key);
    else storage().setItem(key, value);
  } catch {
    /* blocked: the place just isn't remembered */
  }
}

const tab = () => sessionStorage;
const device = () => localStorage;

export async function takeSeat(nameplate: string): Promise<Seat> {
  let id = read(tab, ID_KEY + nameplate);
  let releaseId = id ? await claim(ID_KEY + id) : null;
  if (!id || !releaseId) {
    id = crypto.randomUUID();
    releaseId = (await claim(ID_KEY + id))!;
    write(tab, ID_KEY + nameplate, id);
  }
  const releaseHost = await claim(HOST_KEY + nameplate);
  return {
    id,
    hostToken:
      read(tab, HOST_KEY + nameplate) ??
      (releaseHost ? read(device, HOST_KEY + nameplate) : undefined),
    keepHostToken(token) {
      write(tab, HOST_KEY + nameplate, token);
      write(device, HOST_KEY + nameplate, token);
    },
    forget: () => write(tab, ID_KEY + nameplate, null),
    release() {
      releaseId?.();
      releaseHost?.();
    },
  };
}
