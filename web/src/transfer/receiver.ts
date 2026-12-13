import { DATA_OVERHEAD } from '../lib/appCrypto.ts';
import { celebrate } from '../lib/confetti.ts';
import type { Step } from '../lib/debugInfo.ts';
import { bloop } from '../lib/sound.ts';
import { cachedQuota } from '../lib/quotaCache.ts';
import { sealedStorage, storage } from '../lib/storage.ts';
import { definitelyTooBig } from '../lib/storageFit.ts';
import { Incoming, displayName, type FileOffer } from '../lib/transfer.ts';
import { reasonFor, type FailReason } from '../lib/transferErrors.ts';
import { alertMe } from '../room/alert.ts';
import { askedAbout } from '../room/approval.ts';
import { clearTransferError, patch, updateInbox, useBloop, type InboxItem } from '../store.ts';
import { BundleAnswers } from './dropBundle.ts';
import type { Peer } from '../transport/peer.ts';
import { nativeTransfers } from '../platform/nativeTransfer.ts';
import { contactFor, takesAtOnce } from './acceptRule.ts';
import { FolderAnswers, cardOf, showCard, unsafePath } from './inboxCard.ts';
import { topFolder } from '../lib/relPath.ts';
import type { Arriving } from './inbound.ts';
import { receiveFailed, senderLostIt } from './receiveFail.ts';
import { Gate } from './gate.ts';
import { PerId } from './perId.ts';
import { canFetch } from './iroh.ts';
import { takeViaIroh } from './irohReceive.ts';

/** The storage estimate, asked for once in a few seconds however many files arrive. */
const quota = cachedQuota(() => storage.quota());
/** Files started at once: enough to hide the storage worker's delay, few enough not to flood it. */
const BEGIN_AT_ONCE = 8;
const PROGRESS_STEP = 1024 * 1024;
/** Progress is reported at most this often: every report redraws both screens. */
const PROGRESS_MS = 150;

/** The inbox entry for file `id` offered by the device with key `from`. */
const itemOf = (from: string, id: string) =>
  useBloop.getState().inbox.find((i) => i.id === id && i.from === from);

export interface ReceiverHost {
  /** This device's identity key. */
  myKey(): string;
  /** The connected device with this key that we may talk to, if any. */
  peerFor(key: string): Peer | undefined;
}

/**
 * Receiving files: offers (asked first or taken at once), storage and quota checks, sealed chunks
 * written as they arrive, progress back to the sender, and the receiver's pause, cancel and retry.
 */
export class Receiver {
  /** Offers waiting for the person's Accept or Decline. */
  private offered = new Map<string, { p: Peer; m: FileOffer }>();
  private failWrite = false;
  /**
   * Files the app is fetching over iroh: their latest offer (for the old way, if that fails) and
   * the app's id for the receive (to pause, resume or cancel it).
   */
  private viaIroh = new Map<string, { p: Peer; m: FileOffer; nativeId?: string }>();
  /**
   * Who offered each file id. One offer goes to every device it is sent to with the same id, so
   * another device in the room knows it: only the first device to offer an id may use it.
   */
  private owners = new Map<string, string>();
  private folders = new FolderAnswers();
  private bundles = new BundleAnswers();
  /** Offers being taken in the background, by file id. */
  private offering = new PerId();
  private gate = new Gate(BEGIN_AT_ONCE);

  constructor(
    private readonly host: ReceiverHost,
    /** The desktop app's own transfers (iroh); null in a browser. */
    private readonly native = nativeTransfers(),
  ) {}

  /**
   * An offer from the wire: taken in the background, so the messages behind it (progress, other
   * offers) are not held up while it waits on storage. Offers of one file stay in order.
   */
  offerInBackground(p: Peer, m: FileOffer) {
    this.offering.start(m.id, () => this.offer(p, m), (e) => console.warn('bloop: an offer failed', String(e)));
  }

  /** Resolves once an offer still being taken for file `id` is dealt with (a cancel must not pass it). */
  settled(id: string) {
    return this.offering.settled(id);
  }

  /** A device offers a file: take it now, or ask first. */
  async offer(p: Peer, m: FileOffer) {
    const from = p.device!.key;
    const owner = this.owners.get(m.id) ?? useBloop.getState().inbox.find((i) => i.id === m.id)?.from;
    if (owner && owner !== from) return;
    this.owners.set(m.id, from);
    if (unsafePath(m)) {
      console.warn('bloop: refused a file whose folder path is not safe');
      p.send({ t: 'bad', id: m.id, reason: 'unsafe' });
      return;
    }
    // A later file of a folder or a Drop bundle the person answered as a whole.
    const answered = this.folders.get(from, m) ?? this.bundles.get(from, m);
    if (answered === false) return void p.send({ t: 'bad', id: m.id, reason: 'cancelled' });
    const contact = await contactFor(from);
    const seen = itemOf(from, m.id)?.file;
    // Offered again after a route change: it was already accepted, so carry on.
    const accepted = seen?.status === 'receiving' || seen?.status === 'done';
    // An original behind a preview (`hold`) is always asked about, whoever sent it.
    if (accepted || (!m.hold && (answered || takesAtOnce(useBloop.getState(), from, contact)))) {
      await this.begin(p, m);
      return;
    }
    // Ask first: the receiver sees the name and size and picks. Nothing is stored or sent until Accept.
    this.offered.set(m.id, { p, m });
    const file = cardOf(m, { store: '', received: 0, status: 'offered' });
    showCard(from, m.id, file);
    if (seen?.status === 'offered') return;
    bloop('file');
    askedAbout(p.device!, file.name);
  }

  acceptOffer(id: string) {
    const o = this.offered.get(id);
    if (!o) return;
    this.offered.delete(id);
    void this.begin(o.p, o.m);
  }

  /** The receiver says no: the sender gets a quiet "cancelled" and no byte moves. */
  declineOffer(id: string) {
    const o = this.offered.get(id);
    this.offered.delete(id);
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== id) }));
    o?.p.send({ t: 'bad', id, reason: 'cancelled' });
  }

  /** Accept or Decline for a whole folder: the files offered now, and its later ones as they come. */
  answerFolder(from: string, batch: string, folder: string, accept: boolean) {
    this.folders.set(from, batch, folder, accept);
    this.answerOffered(accept, (i) => {
      const f = i.file!;
      return i.from === from && f.batch === batch && !!f.folder && topFolder(f.folder) === topFolder(folder);
    });
  }

  /** Accept all or Decline for a whole Drop bundle: the files offered now, and its later ones as they come. */
  answerBundle(from: string, bundle: string, accept: boolean) {
    this.bundles.set(from, bundle, accept);
    this.answerOffered(accept, (i) => i.from === from && i.file!.bundle?.id === bundle);
  }

  private answerOffered(accept: boolean, which: (i: InboxItem) => boolean) {
    for (const i of useBloop.getState().inbox) {
      if (i.file?.status !== 'offered' || !which(i)) continue;
      if (accept) this.acceptOffer(i.id);
      else this.declineOffer(i.id);
    }
  }

  /** Pause or resume a file that is still arriving. The sender holds its chunks until resumed. */
  setPaused(id: string, on: boolean) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    if (!item?.file || item.file.status !== 'receiving') return;
    const p = this.host.peerFor(item.from);
    if (!p) return;
    updateInbox(id, (i) => ({ ...i, file: { ...i.file!, paused: on } }));
    // App to app, the app stops and starts it again from every full chunk it kept.
    const native = this.viaIroh.get(id)?.nativeId;
    if (native) void (on ? this.native?.pause(native) : this.native?.resume(native));
    p.send({ t: 'pause', id, on });
  }

  /** App to app: stop the app's receive, deleting its partial file. */
  private cancelIroh(id: string) {
    const native = this.viaIroh.get(id)?.nativeId;
    if (native) void this.native?.cancel(native);
  }

  /** The receiver's own Cancel on a file that is still arriving: stop, delete the partial file, tell the sender. */
  cancel(id: string) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    const f = item?.file;
    if (!item || !f || f.status !== 'receiving') return;
    const p = this.host.peerFor(item.from);
    this.cancelIroh(id);
    p?.inbound.drop(id);
    if (f.store) void storage.remove(f.store).catch(() => {});
    clearTransferError(id, 'receive');
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== id) }));
    p?.send({ t: 'bad', id, reason: 'cancelled' });
  }

  /** The sender cancelled a file that is still arriving: drop it quietly. */
  aborted(p: Peer, id: string) {
    const item = itemOf(p.device!.key, id);
    if (!item?.file || item.file.status === 'done') return;
    this.cancelIroh(id);
    p.inbound.drop(id);
    if (item.file.store) void storage.remove(item.file.store).catch(() => {});
    clearTransferError(id, 'receive');
    patch((s) => ({ inbox: s.inbox.filter((i) => i.id !== id) }));
  }

  /**
   * "Rename for this transfer" from the device that offered it: the card takes the new name,
   * unless the file was saved already or the app is writing it to disk under its own name.
   */
  renamed(from: string, id: string, name: unknown) {
    const f = itemOf(from, id)?.file;
    const clean = typeof name === 'string' ? displayName(name.trim()).slice(0, 255) : '';
    if (!f || f.native || f.kept || !clean) return;
    const o = this.offered.get(id);
    if (o) o.m = { ...o.m, name: clean };
    updateInbox(id, (i) => ({ ...i, file: { ...i.file!, name: clean } }));
  }

  /** The person saved a file: the sender gets a receipt ("Saved"), once. */
  kept(id: string) {
    const item = useBloop.getState().inbox.find((i) => i.id === id);
    if (!item?.file || item.file.kept) return;
    updateInbox(id, (i) => ({ ...i, file: { ...i.file!, kept: true } }));
    this.host.peerFor(item.from)?.send({ t: 'saved', id });
  }

  /** Our Retry reached a sender that no longer has the file. */
  noJob(from: string, id: string) {
    const item = itemOf(from, id);
    if (item?.file) senderLostIt(this.host.peerFor, from, id, item.file.name);
  }

  /** Test hook: the next incoming file chunk fails to store, as if this device's storage were full. */
  failNextWrite() {
    this.failWrite = true;
  }

  /** One encrypted chunk of an incoming file. The storage worker opens it as it writes it. */
  async onChunk(p: Peer, arriving: Arriving, chunk: Uint8Array) {
    const inc = arriving.incoming;
    let r: Awaited<ReturnType<Incoming['push']>>;
    try {
      if (this.failWrite) {
        this.failWrite = false;
        throw new DOMException('Test: storage is full', 'QuotaExceededError');
      }
      r = await inc.push(chunk);
    } catch (e) {
      return this.failed(p, inc.offer, inc.store, reasonFor(e), e, 'write');
    }
    const id = inc.offer.id;
    if (r === 'bad') return this.failed(p, inc.offer, inc.store, 'damaged');
    if (r === 'more') {
      const now = performance.now();
      const moved = inc.received - arriving.reported;
      if (moved >= PROGRESS_STEP && now - arriving.reportedAt >= PROGRESS_MS) {
        arriving.reportedAt = now;
        arriving.reported = inc.received;
        p.send({ t: 'prog', id, bytes: inc.received });
        updateInbox(id, (i) => ({ ...i, file: { ...i.file!, received: inc.received } }));
      }
      return;
    }
    p.inbound.drop(id);
    p.send({ t: 'ok', id });
    updateInbox(id, (i) => ({
      ...i,
      file: { ...i.file!, received: inc.offer.size, status: 'done' },
    }));
    bloop('file');
    celebrate();
    if (p.device) alertMe('file', p.device, displayName(inc.offer.name));
  }

  /**
   * Start taking a file: storage, quota check, then tell the sender to go ahead. A few at once at
   * most: each one waits on the storage worker, so a hundred small files must not queue behind one
   * another, nor all start together.
   */
  private begin(p: Peer, m: FileOffer) {
    return this.gate.run(() => this.beginNow(p, m));
  }

  private async beginNow(p: Peer, m: FileOffer) {
    const from = p.device!.key;
    // Offered again (the route changed) while the app fetches it: that carries on and says "ok".
    if (this.viaIroh.has(m.id)) return void this.viaIroh.set(m.id, { p, m });
    if (canFetch(this.native, m.ticket) && !this.doneAlready(m.id))
      return this.fetchViaIroh(p, m, m.ticket!);
    // Named by this device, the sender and the transfer, so two tabs of one browser profile (which
    // share one OPFS) never touch each other's files, and sending the same file twice can't clash.
    const store = `${this.host.myKey().slice(0, 16)}-${from.slice(0, 16)}-${m.id}`;
    clearTransferError(m.id, 'receive');
    // The same file offered again (the route changed): let the last write land before reading the size.
    p.inbound.drop(m.id);
    await p.flushWrites();
    const before = useBloop.getState().inbox.find((i) => i.id === m.id)?.file;
    if (before?.status === 'done') return p.send({ t: 'ok', id: m.id });
    const incoming = new Incoming(m, sealedStorage, store, DATA_OVERHEAD);
    let arriving: Arriving;
    const file = cardOf(m, { store, received: 0, status: 'receiving', paused: before?.paused });
    const show = () => showCard(from, m.id, file);
    try {
      // The key (which also tells the worker where the file will be kept) comes first; the size of
      // what is stored already and the quota need nothing from each other.
      const tag = await p.startReceive(m, store);
      const [q] = await Promise.all([quota(), incoming.start()]);
      // Refuse up front, with a clear reason, a file the browser's storage can't hold.
      // Other files still arriving will take their share too.
      if (q && definitelyTooBig(m.size, q.quota, q.usage + p.inbound.stillToCome())) {
        const err = new Error(
          `No space available: file is ${m.size} bytes, browser storage has ${q.quota - q.usage} left`,
        );
        err.name = 'QuotaExceededError';
        throw err;
      }
      arriving = p.inbound.add(tag, incoming);
    } catch (e) {
      show();
      this.failed(p, m, store, reasonFor(e), e, 'worker');
      return;
    }
    const have = incoming.received;
    if (have) console.info(`bloop: resuming ${m.name} at ${have}`);
    file.received = have;
    show();
    p.send({ t: 'accept', id: m.id, offset: have, ks: m.ks });
    if (m.size === 0) await this.onChunk(p, arriving, new Uint8Array());
  }

  private doneAlready(id: string) {
    return useBloop.getState().inbox.find((i) => i.id === id)?.file?.status === 'done';
  }

  /**
   * App to app: fetched over iroh in the background (not holding up this device's messages). If
   * that fails it is taken the old way, answering the latest offer, with no error shown.
   */
  private fetchViaIroh(p: Peer, m: FileOffer, ticket: string) {
    const from = p.device!.key;
    this.viaIroh.set(m.id, { p, m });
    const started = (nativeId: string) => {
      const going = this.viaIroh.get(m.id);
      if (going) going.nativeId = nativeId;
    };
    void takeViaIroh(this.native!, { ...m, ticket }, from, this.host.peerFor, started).then((how) => {
      const latest = this.viaIroh.get(m.id)!;
      this.viaIroh.delete(m.id);
      if (how === 'old way' && !latest.p.closed)
        void this.begin(latest.p, { ...latest.m, ticket: undefined });
    });
  }

  private failed(p: Peer, offer: FileOffer, store: string, reason: FailReason, cause?: unknown, step?: Step) {
    receiveFailed(this.host.peerFor, p, offer, store, reason, cause, step);
  }
}
