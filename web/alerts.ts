// Being told that something waits while Bloop is closed. Off until turned on.
//
// The browser gives this phone an address at its own notification service
// (Apple, Google or Mozilla). The phone makes a key for it, and gives both to the
// computers it writes with, over the encrypted connection. Such a computer then
// calls the service itself; Bloop has no server for it. The call carries
// nothing at all, so the notice says the same words each time (public/sw.js).
import type { Messages } from "./messages";

type Kept = {
  endpoint: string;
  public: number[];
  private: number[];
  /** What each computer said: that it will ring this phone, or not. */
  told: Record<string, boolean>;
};
type Rig = {
  store: Messages;
  /** The computers messages may go to. */
  friends(): string[];
  /** Ask one to ring this phone. Resolves with whether it will. */
  tell(id: string, k: Kept): Promise<boolean>;
  changed(): void;
};
export const NOTICE_OFF =
  "Notifications are off for Bloop. Allow them in your phone’s settings, then try again.";
export const NOTICE_NONE =
  "This browser can’t show them. On an iPhone, add Bloop to your Home Screen and turn this on there.";

const place = async () => (await navigator.serviceWorker.ready).pushManager;
const able = () =>
  "serviceWorker" in navigator &&
  "PushManager" in window &&
  "Notification" in window;

export class Alerts {
  private kept?: Kept;
  private asking = new Set<string>();
  constructor(private rig: Rig) {}
  get on() {
    return !!this.kept;
  }
  /** The computers that said they do not do this. */
  refused = () =>
    this.rig.friends().filter((id) => this.kept?.told[id] === false);

  /** Picks up what was turned on before. The browser may have forgotten its
      address since, and then gets a new one. */
  async resume() {
    this.kept = await this.rig.store.own<Kept>("alerts");
    if (!this.kept || !able()) return;
    try {
      const now = await (await place()).getSubscription();
      if (now?.endpoint !== this.kept.endpoint) await this.renew();
    } catch {
      // Tried again the next time Bloop opens.
    }
    this.rig.changed();
  }
  /** Asks the person's permission. Throws a sentence for them when it cannot
      be turned on. Must be called from their tap. */
  async turnOn() {
    if (!able()) throw new Error(NOTICE_NONE);
    if ((await Notification.requestPermission()) !== "granted")
      throw new Error(NOTICE_OFF);
    // Nothing answers for it when this copy of the app was never installed.
    if (!(await navigator.serviceWorker.getRegistration()))
      throw new Error(NOTICE_NONE);
    try {
      await this.renew();
    } catch {
      throw new Error("That didn’t work. Check your connection and try again.");
    }
  }
  async turnOff() {
    this.kept = undefined;
    await this.rig.store.setOwn("alerts", undefined);
    this.rig.changed();
    await this.drop();
  }
  /** A computer that could ring this phone may no longer: the old address and
      key stop working for everyone, and the others get new ones. */
  async without(id: string) {
    if (this.kept?.told[id]) await this.renew().catch(() => this.turnOff());
  }
  /** `id` is there now. Tell it how to ring, if it does not know. */
  async shown(id: string) {
    const k = this.kept;
    if (!k || k.told[id] || this.asking.has(id)) return;
    if (!this.rig.friends().includes(id)) return;
    this.asking.add(id);
    try {
      const yes = await this.rig.tell(id, k);
      if (this.kept !== k || k.told[id] === yes) return;
      k.told[id] = yes;
      await this.rig.store.setOwn("alerts", k);
      this.rig.changed();
    } catch {
      // It went away. Asked again when it is back.
    } finally {
      this.asking.delete(id);
    }
  }
  /** Once the address is gone, the service tells computers so by itself. */
  private async drop() {
    if (!able()) return;
    const reg = await navigator.serviceWorker.getRegistration();
    const old = await reg?.pushManager.getSubscription();
    await old?.unsubscribe();
  }
  private async renew() {
    await this.drop();
    const pair = await crypto.subtle.generateKey(
      { name: "ECDSA", namedCurve: "P-256" },
      true,
      ["sign", "verify"],
    );
    const open = new Uint8Array(
      await crypto.subtle.exportKey("raw", pair.publicKey),
    );
    const { d } = await crypto.subtle.exportKey("jwk", pair.privateKey);
    const secret = atob(d!.replaceAll("-", "+").replaceAll("_", "/"));
    const { endpoint } = await (
      await place()
    ).subscribe({ userVisibleOnly: true, applicationServerKey: open });
    const next = {
      endpoint,
      public: [...open],
      private: [...secret].map((c) => c.charCodeAt(0)),
      told: {},
    };
    await this.rig.store.setOwn("alerts", next);
    this.kept = next;
    this.rig.changed();
    for (const id of this.rig.friends()) void this.shown(id);
  }
}
