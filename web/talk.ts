// Bloop Message on the phone, while it is on: which computers it is with, the
// store, the engine's end, and what is on its way. Nothing here exists while it
// is off: no database, no protocol, no timer.
import type { Engine, Mail } from "./engine/phone.js";
import { Alerts } from "./alerts";
import { Messages, isGroup, type Spoken, type Writing } from "./messages";
import type { Change } from "../ui/message-rules";
import { Outbox } from "./outbox";
import type { Device } from "./line";

/** What is kept about it outside the encrypted store. */
export type Choice = { on: boolean; with: string[] };
export function choice(stored: unknown): Choice {
  const c = stored as Partial<Choice> | null;
  return {
    on: c?.on === true,
    with: Array.isArray(c?.with)
      ? c.with.filter((id): id is string => typeof id === "string")
      : [],
  };
}
type Rig = {
  engine(): Engine;
  devices(): Device[];
  changed(): void;
};
export class Talk {
  readonly outbox: Outbox;
  readonly alerts: Alerts;
  private friends: string[] = [];
  /** Made with the first engine, and given to each one after it. */
  mail?: Mail;
  private stop: () => void;
  private constructor(
    readonly store: Messages,
    private rig: Rig,
  ) {
    this.stop = store.watch(rig.changed);
    store.personal = this.may;
    // Somebody met in a group is known by the id alone.
    const route = (id: string) =>
      rig.devices().find((d) => d.id === id)?.route ?? id;
    this.outbox = new Outbox({
      waiting: (id) => this.reaches(id) && store.waiting(id),
      hand: (id) => rig.engine().hand_over(route(id)),
    });
    this.alerts = new Alerts({
      store,
      friends: () => this.friends.filter((id) => this.may(id)),
      tell: (id, k) =>
        rig
          .engine()
          .wake_me(
            route(id),
            k.endpoint,
            Uint8Array.from(k.public),
            Uint8Array.from(k.private),
          ),
      changed: rig.changed,
    });
  }
  static async open(rig: Rig) {
    return new Talk(await Messages.open(), rig);
  }
  /** Messages may go to and come from this computer. */
  may = (id: string) =>
    this.friends.includes(id) && this.rig.devices().some((d) => d.id === id);
  /** Something may go there: also to somebody who only shares a group. */
  private reaches = (id: string) =>
    this.may(id) || !this.rig.devices().some((d) => d.id === id);
  /** Take what waits in this talk to whoever it is for. */
  private kick(id: string) {
    for (const d of isGroup(id) ? this.store.waitingFor(id) : [id])
      this.outbox.kick(d);
  }
  allow(ids: string[]) {
    this.friends = ids;
    this.mail?.friends(ids);
  }
  /** Messages go out from here on. */
  begin() {
    this.mail?.friends(this.friends);
    void this.alerts.resume().catch(() => {});
    this.wake();
  }
  wake() {
    for (const id of this.friends) this.outbox.kick(id);
    for (const g of this.store.groups()) this.kick(g.key);
  }
  /** This computer is there right now. */
  shown(id: string) {
    if (!this.may(id)) return;
    this.outbox.shown(id);
    void this.alerts.shown(id);
  }
  async write(id: string, w: Writing) {
    await this.store.write(id, w);
    this.kick(id);
  }
  async alter(id: string, seq: number, change: Change) {
    if (await this.store.alter(id, seq, change)) this.kick(id);
  }
  /** Leave a group, and tell the others. */
  async leave(id: string) {
    await this.store.leave(id);
    this.kick(id);
  }
  async attach(...a: Parameters<Messages["attach"]>) {
    await this.store.attach(...a);
    this.outbox.kick(a[0]);
  }
  speak(id: string, live: boolean, re?: string): Spoken {
    const s = this.store.speak(id, live, re);
    const kick = <A extends unknown[]>(f: (...a: A) => Promise<void>) => {
      return async (...a: A) => {
        await f(...a);
        this.kick(id);
      };
    };
    let first = true;
    return {
      ...s,
      add: async (bytes, ms) => {
        await s.add(bytes, ms);
        // One try takes the rest along while it is spoken.
        if (s.live && first) this.outbox.kick(id);
        first = false;
      },
      end: kick(s.end),
    };
  }
  /** Everything said with this computer goes, on this phone. */
  async forget(id: string) {
    this.allow(this.friends.filter((x) => x !== id));
    await this.mail?.forget(id);
    await this.alerts.without(id);
  }
  async close() {
    this.stop();
    this.outbox.end();
    await this.store.close();
  }
}
