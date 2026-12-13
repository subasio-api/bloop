import { nostrRelays } from '../lib/env.ts';
import { identity } from '../lib/identity.ts';
import { listContacts, onContactsChange, type Contact } from '../lib/contacts.ts';
import { onLeaving } from '../platform/leaving.ts';
import { desktopPeople } from '../platform/desktopContacts.ts';
import { dayOf, incomingSlot, openRecord, outgoingSlot, type Slot } from '../lib/rendezvous.ts';
import { RENDEZVOUS_KIND, LIFETIME_S, sealedIn, slotEvent } from './nostr/rendezvousEvent.ts';
import type { NostrEvent } from './nostr/event.ts';
import { RelayPool } from './nostr/relays.ts';
import { myKnock, notify, onKnockChange, seen } from './presenceStatus.ts';

// Who of the people you know has bloop open right now, with no server: each device, while open, publishes a
// sealed "I am here" record under a key only the contact can derive (`lib/rendezvous.ts`) to the public Nostr
// relays, and watches the same for each contact. A goodbye record on closing; a record older than a couple of
// minutes counts as closed, so a crash is noticed too. The relays see random keys and equal-sized ciphertext.

const TICK_MS = 10_000;
const REPUBLISH_MS = 20_000;
const SETTLE_MS = 3_000;

interface Watched {
  contact: Contact;
  slots: Slot[];
  out: Slot;
}

let started = false;

/** Starts publishing and watching while the app is open. Safe to call again. */
export function startPresence(): void {
  if (started) return;
  started = true;
  void run().catch((err) => console.warn('bloop presence', String(err)));
}

async function run(): Promise<void> {
  const me = await identity();
  // A second tab of one browser runs as a throwaway device, which none of your contacts know.
  if (me.throwaway) return;
  const slotCache = new Map<string, Slot>();
  const slotFor = (kind: 'in' | 'out', c: Contact, day: number) => {
    const id = `${kind}:${c.key}:${day}`;
    let s = slotCache.get(id);
    if (!s) {
      s = (kind === 'in' ? incomingSlot : outgoingSlot)(c.pairSecret, me.key, c.key, day);
      slotCache.set(id, s);
    }
    return s;
  };
  let watched: Watched[] = [];
  let pool: RelayPool | undefined;
  let lastCreated = 0;
  let lastPublish = 0;
  let authors = '';

  const refresh = (contacts: Contact[], now = Date.now()) => {
    const day = dayOf(now);
    watched = contacts.map((contact) => ({
      contact,
      // Yesterday and tomorrow too: clocks and time zones straddle midnight.
      slots: [day - 1, day, day + 1].map((d) => slotFor('in', contact, d)),
      out: slotFor('out', contact, day),
    }));
    for (const key of [...seen.keys()]) if (!contacts.some((c) => c.key === key)) seen.delete(key);
    const list = watched.flatMap((w) => w.slots.map((s) => s.author)).sort();
    const next = list.join(',');
    if (next === authors) return;
    authors = next;
    if (!list.length) {
      pool?.close();
      pool = undefined;
    } else if (!pool) {
      const relays = nostrRelays();
      if (relays.length)
        pool = new RelayPool(
          relays,
          () => ({
            kinds: [RENDEZVOUS_KIND],
            authors: watched.flatMap((w) => w.slots.map((s) => s.author)),
            since: Math.floor(Date.now() / 1000) - LIFETIME_S,
          }),
          { onEvent, onCount: (open) => open > 0 && hello() },
        );
    } else pool.resubscribe();
  };

  const onEvent = (e: unknown) => {
    const got = sealedIn(e, Date.now() / 1000);
    if (!got) return;
    const w = watched.find((x) => x.slots.some((s) => s.author === got.author));
    const slot = w?.slots.find((s) => s.author === got.author);
    if (!w || !slot) return;
    void openRecord(slot, got.sealed).then((record) => {
      const created = (e as { created_at: number }).created_at;
      const old = seen.get(w.contact.key);
      if (!record || (old && old.created >= created)) return;
      seen.set(w.contact.key, { created, published: record.published, knock: record.knock });
      notify();
    });
  };

  // The goodbyes are made ahead of time, one second newer than the hello they end: the page has no time to
  // seal anything while it goes away.
  let goodbyes: { at: number; events: NostrEvent[] } = { at: 0, events: [] };

  /** One "I am here" record to every contact, and the goodbye that would end it. */
  const publish = async () => {
    if (!pool) return;
    const now = Math.floor(Date.now() / 1000);
    const created = Math.max(now, lastCreated + 1);
    lastCreated = created + 1;
    lastPublish = Date.now();
    // In the desktop app a hello is the record its Rust side seals (its endpoint, as the contact's trust
    // allows), so Rust's lookup finds it there; the goodbye says only "closed".
    // A hello to someone this device waits for in your 1-on-1 says since when (item 27).
    const app = desktopPeople();
    const appSealed = (w: Watched, published: number, knock?: number) =>
      published && app ? app.sealRecord(w.contact.key, w.out.day, published, knock).catch(() => null) : Promise.resolve(null);
    const make = (published: number, at: number) =>
      Promise.all(
        watched.map(async (w) => {
          const knock = published ? myKnock(w.contact.key) : undefined;
          return slotEvent(w.out, published, at, { sealed: (await appSealed(w, published, knock)) ?? undefined, knock });
        }),
      );
    const [hellos, byes] = await Promise.all([make(now, created), make(0, created + 1)]);
    hellos.forEach((ev) => pool?.publish(ev));
    if (created + 1 > goodbyes.at) goodbyes = { at: created + 1, events: byes };
  };

  const goodbye = () => {
    goodbyes.events.forEach((ev) => pool?.publish(ev));
    goodbyes = { at: goodbyes.at, events: [] };
  };

  // The goodbye of the page this one replaces (a reload, a new tab) may be a second newer than this page's
  // first hello, and then wins at the relay. A second hello a moment later comes after it.
  let settling = false;
  const hello = () => {
    void publish();
    if (settling) return;
    settling = true;
    setTimeout(() => {
      settling = false;
      void publish();
    }, SETTLE_MS);
  };

  const reload = () => void listContacts().then((c) => (refresh(c), publish()));
  onContactsChange(reload);
  onKnockChange(() => void publish());
  reload();
  setInterval(() => {
    const now = Date.now();
    void listContacts().then((c) => {
      refresh(c, now);
      if (now - lastPublish >= REPUBLISH_MS) void publish();
    });
    notify(); // a record may have aged past the window
  }, TICK_MS);
  // Back after the goodbye went out (a cancelled leave, the back/forward cache): say hello again.
  onLeaving(goodbye, hello);
}
