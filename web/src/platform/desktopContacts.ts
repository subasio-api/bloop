/**
 * The desktop app's Rust side, for what depends on your people (item 10): it is handed the
 * contacts list (trust decides which of its two endpoints deals with whom, and whom the home relay
 * serves), makes and opens Capsules, and runs the home relay and "Always hide Tor use". In a
 * browser `desktopPeople()` is null, so nothing here runs there.
 */
import { isTauri } from './desktop.ts';

/** One contact as the app's Rust side takes it. */
export interface ContactForApp {
  /** Identity key, hex. */
  key: string;
  trusted: boolean;
  /** The pair secret, hex. */
  pairSecret: string;
}

/** The home relay as Settings shows it (never the public address). */
export interface HomeRelayView {
  on: boolean;
  port: number | null;
  /** Its certificate's SHA-256, hex: contacts pin it. */
  pin: string | null;
  /** The router forwards its port, so contacts away from home reach it. */
  forwarded: boolean;
}

export interface CapsuleMade {
  path: string;
  files: number;
  bytes: number;
}

export interface CapsuleOpened {
  /** Who made it: their identity key, hex. */
  from: string;
  saved: string[];
}

export interface DesktopPeople {
  sync(me: string, contacts: ContactForApp[]): Promise<void>;
  setHideTor(on: boolean): Promise<void>;
  homeRelay(on?: boolean): Promise<HomeRelayView>;
  /** Asks which files go in it, then where to save it; null if the person cancels either. */
  makeCapsule(contact: string, name: string): Promise<CapsuleMade | null>;
  /** Asks for a `.beam` file and saves what is in it to Downloads; null if the person cancels. */
  openCapsule(): Promise<CapsuleOpened | null>;
  /** Opens the Capsule a double-click brought (item 28) into Downloads; null if none waits. */
  openPendingCapsule(): Promise<CapsuleOpened | null>;
  /** Calls `fn` when a second launch brings a Capsule; returns a function that stops listening. */
  onCapsuleFile(fn: () => void): () => void;
  /**
   * This device's presence record for `contact`'s slot on `day`, sealed by Rust with the app's
   * endpoint in it as their trust allows (item 26) and `knock` while a 1-on-1 waits for them
   * (item 27); null for someone who is not a contact there.
   */
  sealRecord(contact: string, day: number, published: number, knock?: number): Promise<Uint8Array | null>;
}

const invoke = async <T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
  const core = await import('@tauri-apps/api/core');
  return core.invoke<T>(cmd, args);
};

const tauri: DesktopPeople = {
  sync: (me, contacts) => invoke('contacts_sync', { me, contacts }),
  setHideTor: (on) => invoke('tor_hide_set', { on }),
  homeRelay: (on) =>
    invoke(on === undefined ? 'home_relay_status' : on ? 'home_relay_start' : 'home_relay_stop'),
  async makeCapsule(contact, name) {
    // Rust's picker, so only what the person chose can go in it.
    const paths = await invoke<string[]>('native_pick', { directory: false });
    return paths.length ? invoke('capsule_make', { paths, contact, name }) : null;
  },
  openCapsule: () => invoke('capsule_open'),
  openPendingCapsule: () => invoke('capsule_open_pending'),
  onCapsuleFile(fn) {
    let stop = () => {};
    let gone = false;
    void import('@tauri-apps/api/event').then(({ listen }) =>
      listen('capsule-file', fn).then((off) => (gone ? off() : (stop = off))),
    );
    return () => {
      gone = true;
      stop();
    };
  },
  async sealRecord(contact, day, published, knock) {
    const sealed = await invoke<number[] | null>('rendezvous_seal', { contact, day, published, knock: knock ?? null });
    return sealed ? Uint8Array.from(sealed) : null;
  },
};

/** The app's people-dependent commands, or null in a browser. */
export const desktopPeople = (): DesktopPeople | null => (isTauri() ? tauri : null);
