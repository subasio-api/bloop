import { celebrate } from '../lib/confetti.ts';
import { contactFor } from '../lib/contactSync.ts';
import { detailOf, type FailDetail } from '../lib/debugInfo.ts';
import { perf } from '../lib/perf.ts';
import { bloop } from '../lib/sound.ts';
import type { FileOffer } from '../lib/transfer.ts';
import { reasonFor, sayReason, type FailReason } from '../lib/transferErrors.ts';
import { addTransferError, clearTransferError, patch } from '../store.ts';
import { REROUTED } from '../transport/link.ts';
import type { Peer } from '../transport/peer.ts';
import { nativeTransfers, type NativeOffer } from '../platform/nativeTransfer.ts';
import { HIGH_WATER } from '../transport/routes.ts';
import { cipher } from './cipher.ts';
import { offerIroh, withdrawIroh } from './iroh.ts';
import { folderOf, readChunks, type Outgoing } from './outgoing.ts';
import { pace } from './pacing.ts';
import { offerFor } from './prepare.ts';
import { bundleFields, newBundle } from './dropBundle.ts';
import { ahead } from './sealed.ts';
import { SendQueue, type Queued } from './sendQueue.ts';
import { canRename, logSent, renameSent, setSent, useSent } from './sentLog.ts';

interface Job {
  offer: FileOffer;
  file: Outgoing;
  /** Called once the file has left the queue for this device (confirmed, refused, cancelled or failed). */
  settled?: (key: string) => void;
}

/**
 * Sending files: one queue per receiving device, each file offered, then sealed and streamed once
 * accepted. A file stays queued until the receiver confirms it, so a reconnect or a route change
 * resumes it from the last chunk the receiver stored.
 */
export class Sender {
  private outbox = new SendQueue<Job>();
  /** Every file offered this session, by offer id, so a receiver's Retry can ask for it again. */
  private sent = new Map<string, Job>();
  /** Who each of those files went to: only they may ask for it again. */
  private sentTo = new Map<string, Set<string>>();
  /** Files being read and hashed before they can be queued. */
  private preparing = 0;
  /** App-to-app offers of the attempts going now, by device and file, so Cancel can stop them. */
  private viaIroh = new Map<string, NativeOffer>();

  constructor(
    /** The connected device with this key that we may send to, if any. */
    private readonly peerFor: (key: string) => Peer | undefined,
    /** The desktop app's own transfers (picked paths, iroh); null in a browser. */
    private readonly native = nativeTransfers(),
  ) {}

  async sendFiles(files: Outgoing[], keys: string[], settled?: (key: string) => void) {
    if (keys.length) patch({ sentOnce: true });
    // The files of a folder picked or dropped together are shown and saved together.
    const batch = files.some(folderOf) ? crypto.randomUUID() : undefined;
    // Two or more files sent together are one Drop bundle: the receiver answers them as one.
    const bundle = newBundle(files.length);
    for (const file of files) {
      this.preparing++;
      const made = await offerFor(file, this.native, batch, () => void this.sendFiles([file], keys, settled)).finally(
        () => this.preparing--,
      );
      if (!made) {
        for (const k of keys) settled?.(k);
        continue;
      }
      const offer = { ...made, ...bundleFields(bundle) };
      this.sent.set(offer.id, { offer, file });
      this.sentTo.set(offer.id, new Set(keys));
      const to = Object.fromEntries(keys.map((k) => [k, 'queued' as const]));
      const { id, name, size, path: folder } = offer;
      logSent([{ id, name, size, folder, batch: folder && batch, at: Date.now(), file, to }]);
      for (const k of keys) this.enqueue(k, { offer, file, settled });
    }
  }

  /** "Send this first": these files go ahead of every other file waiting for each device. */
  first(ids: string[]) {
    const set = new Set(ids);
    for (const key of this.outbox.keys()) {
      this.outbox.first(key, set);
      this.pump(key);
    }
  }

  /**
   * "Rename for this transfer": the name the receivers get, not the one on this device's disk.
   * Devices it was offered to already are told; the rest get it with the offer. False if too late.
   */
  rename(id: string, name: string): boolean {
    const job = this.sent.get(id);
    const item = useSent.getState().items.find((i) => i.id === id);
    const clean = name.trim();
    if (!job || !item || !clean || clean.length > 255 || !canRename(item)) return false;
    job.offer.name = clean;
    renameSent(id, clean);
    for (const key of this.sentTo.get(id) ?? []) this.peerFor(key)?.send({ t: 'rename', id, name: clean });
    return true;
  }

  /** A receiver's receipt: it saved the file. Only a device the file went to can say so. */
  receipt(key: string, id: string) {
    if (this.sentTo.get(id)?.has(key)) setSent(id, key, 'saved');
  }

  /** A file is being prepared, or is on its way to a device that is here. */
  transferring(): boolean {
    return this.preparing > 0 || this.outbox.keys().some((key) => this.peerFor(key) !== undefined);
  }

  /** Starts as many queued files to one device as may go at once. */
  pump(key: string) {
    const p = this.peerFor(key);
    if (!p) return;
    for (let e; (e = this.outbox.take(key, p));) void this.sendOne(key, p, e);
  }

  /** The device left: take its progress off the screen (its files stay queued). */
  clear(key: string) {
    this.setSending(key, undefined);
  }

  /**
   * The receiver asked for a file again. False if this device no longer has it, or never sent it
   * to that device (another device in the room may know the id: offers share it).
   */
  resend(key: string, id: string): boolean {
    const job = this.sent.get(id);
    if (!job || !this.sentTo.get(id)?.has(key)) return false;
    clearTransferError(`${id}:${key}`, 'send');
    this.enqueue(key, job);
    return true;
  }

  /** The receiver says how much of a file it has stored. */
  progress(key: string, id: string, bytes: number) {
    // App to app there is no "accept": the first progress says it is on its way.
    const item = useSent.getState().items.find((i) => i.id === id);
    if (item?.to[key] === 'offered') setSent(id, key, 'sending');
    this.outbox.progress(key, id, bytes);
    this.setSending(key, this.outbox.fraction(key));
  }

  /** The sender's own Cancel on the file whose progress is shown: stop, and tell the receiver to drop it. */
  cancel(key: string) {
    const job = this.outbox.head(key);
    const p = this.peerFor(key);
    if (!job || !p) return;
    p.waits.aborted.add(job.offer.id);
    // App to app, the app stops it too: the receiving app deletes its partial file.
    const via = this.viaIroh.get(`${key}:${job.offer.id}`);
    if (via) void this.native?.cancel(via.id).catch(() => {});
    p.send({ t: 'abort', id: job.offer.id });
    // The receiver doesn't answer for a file it was told to drop, so stop waiting for one.
    p.waits.resolve(job.offer.id, 'result', { t: 'bad', id: job.offer.id, reason: 'cancelled' });
  }

  private enqueue(key: string, job: Job) {
    setSent(job.offer.id, key, 'queued');
    this.outbox.add(key, job);
    this.pump(key);
  }

  /** Progress shown on a device's card; nothing to show takes it away. */
  private setSending(key: string, fraction: number | undefined) {
    patch((s) => {
      const { [key]: _, ...rest } = s.sending;
      return { sending: fraction === undefined ? rest : { ...rest, [key]: fraction } };
    });
  }

  /** One attempt at one file. It stays queued until confirmed, so a reconnect resumes it. */
  private async sendOne(key: string, p: Peer, entry: Queued<Job>) {
    const { job } = entry;
    const startedAt = performance.now();
    // If the route changes under this attempt it starts again, from the last chunk the receiver stored.
    const epoch = p.link.epoch;
    const moved = () => p.link.epoch !== epoch;
    let ks: string | undefined;
    let viaIroh: NativeOffer | undefined;
    try {
      // Every attempt gets a fresh transfer key, so a resume never reuses a nonce.
      const attempt = await p.startSend(job.offer);
      ks = attempt.ks;
      // App to app: the receiving app may fetch it itself over iroh, or still accept the old way.
      viaIroh = await offerIroh(this.native, job.file, p.iroh, contactFor(p.device?.key));
      if (viaIroh) this.viaIroh.set(`${key}:${job.offer.id}`, viaIroh);
      // Under the name it has now: it may have been renamed while it waited.
      const named = { ...attempt, name: job.offer.name };
      p.offer(viaIroh ? { ...named, ticket: viaIroh.ticket } : named);
      setSent(job.offer.id, key, 'offered');
      let accepted = await p.waits.wait(job.offer.id, 'accept');
      // An answer to an earlier attempt, still on its way when the route changed: not ours.
      while (accepted.t === 'accept' && accepted.ks !== attempt.ks)
        accepted = await p.waits.wait(job.offer.id, 'accept');
      let result = accepted;
      if (accepted.t === 'accept') {
        setSent(job.offer.id, key, 'sending');
        // Taken the old way (the receiver couldn't fetch it over iroh): its ticket must not work now.
        withdrawIroh(this.native, viaIroh);
        // A packed chunk carries one flag byte on top (`lib/deflate.ts`).
        const size = p.chunkSize() - (attempt.z ? 1 : 0);
        const pieces = readChunks(job.file, accepted.offset, size, this.native);
        for await (const frame of ahead(pieces, (c) => cipher.seal(attempt.ks!, c))) {
          if (p.closed) throw new Error('peer gone');
          if (p.waits.aborted.has(job.offer.id)) break; // the sender cancelled this file
          if (p.waits.hasEarly(job.offer.id, 'result')) break; // the receiver already gave up on this file
          while (
            p.waits.paused.has(job.offer.id) &&
            !p.closed &&
            !moved() &&
            !p.waits.hasEarly(job.offer.id, 'result')
          )
            await new Promise((r) => setTimeout(r, 100));
          if (p.waits.aborted.has(job.offer.id) || p.waits.hasEarly(job.offer.id, 'result')) break;
          // Held on a metered connection, and kept under the speed cap (settings).
          await pace(frame.byteLength, () => p.closed || moved() || p.waits.aborted.has(job.offer.id));
          if (p.closed) throw new Error('peer gone');
          if (p.waits.aborted.has(job.offer.id)) break;
          if ((p.link.data?.bufferedAmount ?? 0) > HIGH_WATER) await p.drained();
          if (moved()) throw new Error(REROUTED);
          p.link.sendData(frame);
        }
        if (!p.waits.aborted.has(job.offer.id)) result = await p.waits.wait(job.offer.id, 'result');
      }
      this.outbox.finish(key, entry);
      job.settled?.(key);
      if (p.waits.aborted.delete(job.offer.id)) {
        // The sender cancelled: not an error, so nothing is shown.
        setSent(job.offer.id, key, 'declined');
        this.setSending(key, this.outbox.fraction(key));
      } else if (result.t === 'bad' && result.reason === 'cancelled') {
        // The receiver chose not to take this file: that's not an error, so nothing is shown.
        setSent(job.offer.id, key, 'declined');
        this.setSending(key, this.outbox.fraction(key));
      } else if (result.t === 'bad') {
        this.sendFailed(key, job, result.reason ?? 'other', {
          step: 'write',
          errorName: 'ReceiverReported',
          errorMessage: `the other device reported: ${result.reason ?? 'other'}`,
          size: job.offer.size,
          type: job.offer.mime || undefined,
        });
      } else {
        if (result.t === 'ok') {
          setSent(job.offer.id, key, 'done');
          perf.transfer(job.offer.size, performance.now() - startedAt);
          bloop('finished');
          celebrate();
        }
        // The last one shows a full bar for a moment.
        const last = !this.outbox.head(key);
        this.setSending(key, last ? 1 : this.outbox.fraction(key));
        if (last) setTimeout(() => this.outbox.head(key) || this.setSending(key, undefined), 1200);
      }
    } catch (e) {
      // Connection dropped or route changed: the file stays queued, and starts again from the last
      // chunk the receiver stored.
      const why = (e as Error)?.message ?? '';
      if (p.closed || why === 'closed' || why === 'peer gone' || why === REROUTED) {
        setSent(job.offer.id, key, 'queued');
        return;
      }
      // Anything else is a real failure (the file can't be read): say so instead of retrying forever.
      this.outbox.finish(key, entry);
      job.settled?.(key);
      this.sendFailed(
        key,
        job,
        reasonFor(e) === 'other' ? 'read' : reasonFor(e),
        detailOf(e, 'read', job.file),
      );
    } finally {
      if (ks) void cipher.end(ks);
      withdrawIroh(this.native, viaIroh);
      if (viaIroh && this.viaIroh.get(`${key}:${job.offer.id}`) === viaIroh)
        this.viaIroh.delete(`${key}:${job.offer.id}`);
      this.outbox.release(entry, p);
      this.pump(key);
    }
  }

  private sendFailed(key: string, job: Job, reason: FailReason, detail?: FailDetail) {
    const id = `${job.offer.id}:${key}`;
    setSent(job.offer.id, key, 'failed');
    this.setSending(key, this.outbox.fraction(key));
    addTransferError({
      id,
      dir: 'send',
      name: job.offer.name,
      reason: sayReason(reason, 'send'),
      detail,
      retry: () => {
        clearTransferError(id, 'send');
        this.enqueue(key, job);
      },
    });
  }
}
