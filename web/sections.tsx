// The five places of the phone app, and the page about one device. Each of the
// larger features says here what it is for, what the other device has to do,
// and has its switch: nobody should have to know where to look for it.
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowUpFromLine,
  ChevronLeft,
  ChevronRight,
  Laptop,
  MessageSquare,
  Users,
  Monitor,
  Pencil,
  Phone,
  Plus,
  Settings,
  Smartphone,
  Unplug,
  type LucideIcon,
} from "lucide-react";
import type { Bloop, Device } from "./bloop";
import { safety } from "./flow";
import { lastSeen, when } from "./history";
import { KEPT_HERE, type Shown } from "./messages";
import { inGroup } from "../ui/talks";
import { useOnline } from "./network";
import { standing } from "./people";
import { NoteBox } from "./reply";

export type Tab = "send" | "messages" | "calls" | "reach" | "settings";
const TABS: [Tab, string, LucideIcon][] = [
  ["send", "Send", ArrowUpFromLine],
  ["messages", "Messages", MessageSquare],
  ["calls", "Calls", Phone],
  ["reach", "Reach", Monitor],
  ["settings", "Settings", Settings],
];
export function Tabs({
  now,
  go,
  unread,
}: {
  now: Tab;
  go(to: Tab): void;
  unread: number;
}) {
  return (
    <nav className="tabs" aria-label="Bloop">
      {TABS.map(([id, name, Icon]) => {
        const count = id === "messages" ? unread : 0;
        return (
          <button
            key={id}
            data-tab={id}
            aria-current={now === id ? "page" : undefined}
            aria-label={count ? `${name}, ${count} new` : name}
            onClick={() => go(id)}
          >
            <Icon aria-hidden />
            {count > 0 && <span className="badge">{count}</span>}
            <span>{name}</span>
          </button>
        );
      })}
    </nav>
  );
}

export const DeviceIcon = ({ d }: { d: Device }) =>
  d.phone ? <Smartphone aria-hidden /> : <Laptop aria-hidden />;

/** How a device stands, in one line. */
export function Status({ bloop, d }: { bloop: Bloop; d: Device }) {
  const online = useOnline();
  const state = bloop.state(d.id);
  return (
    <small
      className={state === "Direct" || state === "Personal relay" ? "ok" : ""}
    >
      {!online
        ? "Offline. Waiting for the network."
        : {
            Direct: "Ready",
            "Personal relay": "Ready · through your personal relay",
            Relay: "Ready, but slow. Use the same Wi-Fi for full speed.",
            Looking: "Looking for it…",
            Away: "Not found. Open Bloop on it.",
          }[state]}
    </small>
  );
}

/** One thing at a time that may be refused, and the reason. */
function useTry() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  async function run(f: () => Promise<unknown> | unknown) {
    setBusy(true);
    setProblem("");
    try {
      await f();
    } catch (e) {
      setProblem((e as Error)?.message || "That didn’t work. Try again.");
    } finally {
      setBusy(false);
    }
  }
  const trouble = problem && (
    <p className="bad" role="alert">
      {problem}
    </p>
  );
  return { busy, run, trouble };
}

type Feature = "messages" | "calls" | "reach";
const FEATURES: Record<
  Feature,
  {
    name: string;
    icon: LucideIcon;
    what: string;
    short: string;
    steps: string[];
  }
> = {
  messages: {
    name: "Messages",
    icon: MessageSquare,
    what: "Write to your other devices, and send photos and voice notes along. What you write waits here until the other device is back.",
    short: "Write to your other devices",
    steps: [
      "Turn Messages on here.",
      "On the other device, open Bloop, go to Messages and turn it on there too.",
      "Pick the device here and write.",
    ],
  },
  calls: {
    name: "Calls",
    icon: Phone,
    what: "Talk to whoever is at your computer, and see a window they choose to show you.",
    short: "Talk to whoever is at your computer",
    steps: [
      "Turn Calls on here.",
      "On the computer, open Bloop, go to Calls, turn it on and allow this phone.",
      "Tap Call here. The computer rings, and someone there answers.",
    ],
  },
  reach: {
    name: "Reach",
    icon: Monitor,
    what: "Tell your computer what to do from here: run commands, open apps, use its windows, or ask a free AI that runs on it.",
    short: "Use and check your computer from here",
    steps: [
      "Turn Reach on here.",
      "On the computer, open Bloop, go to Reach and turn it on.",
      "There, choose Allow beside this phone. Then open the computer here and unlock it.",
    ],
  },
};
const CALLS_ONLY =
  "Calls go from this phone to a computer. A phone can’t be called yet.";

/** Turns one of them on or off, and throws a sentence if it could not. */
async function turn(bloop: Bloop, what: Feature, on: boolean) {
  const kept = "This browser won’t remember that, so nothing changed.";
  if (what === "messages") {
    await bloop.setMessage(on);
    // Every device here was connected with the person's own code, so the first
    // time they may all write. Each can be left out again on its own.
    if (on && !bloop.messageChoice().with.length)
      for (const d of bloop.devices) bloop.setFriend(d.id, true);
  } else if (!(what === "calls" ? bloop.setInteract(on) : bloop.setReach(on)))
    throw new Error(kept);
}
const isOn = (bloop: Bloop, what: Feature) =>
  what === "messages"
    ? !!bloop.talk
    : what === "calls"
      ? bloop.interact
      : bloop.reach;

const Steps = ({ of }: { of: Feature }) => (
  <ol className="steps">
    {FEATURES[of].steps.map((s) => (
      <li key={s}>{s}</li>
    ))}
  </ol>
);

/** A feature's page: what it is while it is off, what it is for while on. */
function Page({
  bloop,
  of,
  children,
}: {
  bloop: Bloop;
  of: Feature;
  children: ReactNode;
}) {
  const { name, icon: Icon, what } = FEATURES[of];
  const { busy, run, trouble } = useTry();
  const lost = of === "messages" && !bloop.talk && bloop.messageChoice().on;
  if (!isOn(bloop, of))
    return (
      <>
        <h1>{name}</h1>
        <section className="intro" aria-label={`About ${name}`}>
          <Icon aria-hidden />
          <p>{what}</p>
          <Steps of={of} />
          {of === "calls" && <small>{CALLS_ONLY}</small>}
          {lost && (
            <p className="bad" role="status">
              Messages could not be opened. Close Bloop and open it again.
            </p>
          )}
          {trouble}
          <button
            className="primary big"
            disabled={busy}
            onClick={() => void run(() => turn(bloop, of, true))}
          >
            {busy ? "Turning on…" : `Turn on ${name}`}
          </button>
          <small>Off, none of it runs.</small>
        </section>
      </>
    );
  return (
    <>
      <h1>{name}</h1>
      {children}
      <details className="settings">
        <summary>How it works</summary>
        <div className="panel">
          <p>{what}</p>
          <Steps of={of} />
          {of === "calls" && <small>{CALLS_ONLY}</small>}
          {of === "messages" && <small>{KEPT_HERE}</small>}
        </div>
      </details>
    </>
  );
}
/** Said where a feature needs a computer and none is saved. */
const NoComputer = ({ what, connect }: { what: string; connect(): void }) => (
  <section className="panel">
    <p>{what}</p>
    <button onClick={connect}>
      <Plus /> Connect a computer
    </button>
  </section>
);

const said = (m: Shown, by = "") =>
  `${m.mine ? "You: " : by && `${by}: `}${(m.gone && "Message deleted") || m.text || m.files?.name || (m.voice ? "Voice note" : "")}`;

export function MessagesPage({
  bloop,
  open,
}: {
  bloop: Bloop;
  open(id: string): void;
}) {
  const { talk } = bloop;
  const now = Date.now();
  const known = bloop.devices.map((d) => ({
    name: d.name,
    devices: [{ key: d.id }],
  }));
  const rows = [
    ...bloop.devices.map((d) => ({ d, g: undefined })),
    ...(talk?.store.groups() ?? []).map((g) => ({ d: undefined, g })),
  ]
    .map((r) => ({
      ...r,
      last: talk?.store.list((r.d?.id ?? r.g?.key)!).at(-1),
    }))
    .sort((a, b) => (b.last?.at ?? 0) - (a.last?.at ?? 0));
  return (
    <Page bloop={bloop} of="messages">
      <section className="group" aria-label="Conversations">
        {talk &&
          rows.map(({ d, g, last }) => {
            const id = d?.id ?? g!.key;
            const name = d?.name ?? g!.name;
            const news = talk.store.unread(id);
            const by =
              g && last && inGroup(g, known, undefined).named(last.author);
            if (d && !talk.may(id))
              return (
                <div className="entry" key={d.id}>
                  <DeviceIcon d={d} />
                  <span className="grow">
                    <strong className="clip">{d.name}</strong>
                    <small>Messages are off for it</small>
                  </span>
                  <button
                    aria-label={`Allow messages with ${d.name}`}
                    onClick={() => bloop.setFriend(d.id, true)}
                  >
                    Allow
                  </button>
                </div>
              );
            return (
              <button
                className="entry"
                key={id}
                data-talk={id}
                aria-label={`${g ? "Group" : "Messages with"} ${name}${news ? `, ${news} new` : ""}`}
                onClick={() => open(id)}
              >
                {d ? <DeviceIcon d={d} /> : <Users aria-hidden />}
                <span className="grow">
                  <strong className="clip">{name}</strong>
                  <small className="clip">
                    {last
                      ? last.news
                        ? `${by} ${last.text}`
                        : said(last, by)
                      : "Nothing written yet"}
                  </small>
                </span>
                {last && <small>{when(last.at, now)}</small>}
                {news > 0 ? (
                  <span className="badge">{news}</span>
                ) : (
                  <ChevronRight className="go" aria-hidden />
                )}
              </button>
            );
          })}
      </section>
    </Page>
  );
}

export function CallsPage({
  bloop,
  call,
  connect,
}: {
  bloop: Bloop;
  call(id: string): void;
  connect(): void;
}) {
  const computers = bloop.devices.filter((d) => !d.phone);
  return (
    <Page bloop={bloop} of="calls">
      {!computers.length ? (
        <NoComputer what={CALLS_ONLY} connect={connect} />
      ) : (
        <section className="group" aria-label="Computers to call">
          {computers.map((d) => (
            <div className="entry" key={d.id}>
              <DeviceIcon d={d} />
              <span className="grow">
                <strong className="clip">{d.name}</strong>
                <Status bloop={bloop} d={d} />
              </span>
              <button
                className="primary"
                aria-label={`Call ${d.name}`}
                onClick={() => call(d.id)}
              >
                <Phone aria-hidden /> Call
              </button>
            </div>
          ))}
        </section>
      )}
      <small>
        The computer has to have Calls on and allow this phone. The microphone
        is only used during a call.
      </small>
    </Page>
  );
}

export function ReachPage({
  bloop,
  open,
  connect,
}: {
  bloop: Bloop;
  open(id: string): void;
  connect(): void;
}) {
  const computers = bloop.devices.filter((d) => !d.phone);
  return (
    <Page bloop={bloop} of="reach">
      {!computers.length ? (
        <NoComputer
          what="Reach works on a computer, and none is connected yet."
          connect={connect}
        />
      ) : (
        <section className="group" aria-label="Your computers">
          {computers.map((d) => (
            <button
              className="entry"
              key={d.id}
              aria-label={`Reach ${d.name}`}
              onClick={() => open(d.id)}
            >
              <DeviceIcon d={d} />
              <span className="grow">
                <strong className="clip">{d.name}</strong>
                <Status bloop={bloop} d={d} />
              </span>
              <ChevronRight className="go" aria-hidden />
            </button>
          ))}
        </section>
      )}
      <small>
        Nothing is open by itself: you allow this phone once on the computer,
        and unlock it here each time.
      </small>
    </Page>
  );
}

export function SettingsPage({
  bloop,
  open,
  connect,
  relay,
}: {
  bloop: Bloop;
  /** The page about one device. */
  open(id: string): void;
  connect(): void;
  relay: ReactNode;
}) {
  const { busy, run, trouble } = useTry();
  const { talk, devices } = bloop;
  const nameOf = (id: string) => devices.find((d) => d.id === id)?.name ?? "";
  const chosen = bloop.messageChoice().with;
  return (
    <>
      <h1>Settings</h1>
      <section aria-labelledby="set-features">
        <h2 id="set-features">Features</h2>
        <div className="group">
          {(Object.keys(FEATURES) as Feature[]).map((f) => {
            const { name, short, icon: Icon } = FEATURES[f];
            return (
              <label className="entry" key={f}>
                <Icon aria-hidden />
                <span className="grow">
                  <strong>{name}</strong>
                  <small id={`about-${f}`}>{short}</small>
                </span>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={name}
                  aria-describedby={`about-${f}`}
                  checked={isOn(bloop, f)}
                  disabled={busy}
                  onChange={(e) => {
                    const on = e.target.checked;
                    void run(() => turn(bloop, f, on));
                  }}
                />
              </label>
            );
          })}
        </div>
        {trouble}
        <small>
          Each has its own page below. The other device needs it on, too.
        </small>
      </section>

      {talk && (
        <section aria-labelledby="set-messages" data-message-settings>
          <h2 id="set-messages">Messages</h2>
          <div className="group">
            {devices.map((d) => (
              <label className="entry" key={d.id}>
                <span className="grow clip">{d.name}</span>
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={`Messages with ${d.name}`}
                  checked={chosen.includes(d.id)}
                  onChange={(e) => bloop.setFriend(d.id, e.target.checked)}
                />
              </label>
            ))}
            <label className="entry">
              <span className="grow">
                Show when a message waits
                <small>
                  While Bloop is closed, a computer can ask your phone’s
                  notification service to show that something waits. It never
                  says who or what.
                </small>
              </span>
              <input
                type="checkbox"
                role="switch"
                aria-label="Show when a message waits"
                checked={talk.alerts.on}
                disabled={busy}
                onChange={(e) => {
                  const on = e.target.checked;
                  void run(() =>
                    on ? talk.alerts.turnOn() : talk.alerts.turnOff(),
                  );
                }}
              />
            </label>
          </div>
          {talk.alerts.refused().map((id) => (
            <small key={id} role="status">
              {nameOf(id)} doesn’t do this. It has to be turned on there, in
              Settings.
            </small>
          ))}
          <small>{KEPT_HERE}</small>
        </section>
      )}

      <section aria-labelledby="set-devices">
        <h2 id="set-devices">Devices</h2>
        <div className="group">
          {devices.map((d) => (
            <button className="entry" key={d.id} onClick={() => open(d.id)}>
              <DeviceIcon d={d} />
              <strong className="grow clip">{d.name}</strong>
              <ChevronRight className="go" aria-hidden />
            </button>
          ))}
          <button className="entry" onClick={connect}>
            <Plus aria-hidden />
            <span className="grow">Connect a device</span>
          </button>
        </div>
      </section>

      <section aria-labelledby="set-network">
        <h2 id="set-network">Connection</h2>
        {relay}
      </section>

      <section aria-labelledby="set-about">
        <h2 id="set-about">About</h2>
        <dl className="group" data-about>
          <div className="entry">
            <dt className="grow">Version</dt>
            <dd data-version>
              {__BLOOP_VERSION__ || "Unknown"}
              {__BLOOP_BUILD__ && ` (${__BLOOP_BUILD__})`}
            </dd>
          </div>
          <div className="entry stack">
            <dt className="grow">This phone’s safety ID</dt>
            <dd>
              <code>{safety(bloop.id)}</code>
            </dd>
          </div>
        </dl>
        <small>
          Everything is encrypted between your devices. No account, and nothing
          is kept on a server. A new version is there the next time you open
          Bloop.
        </small>
      </section>
    </>
  );
}

/** Everything about one device, and everything to do with it. */
export function DevicePage({
  bloop,
  d,
  back,
  send,
  talk,
  call,
  reach,
  disconnect,
}: {
  bloop: Bloop;
  d: Device;
  back(): void;
  /** Choose files for it. */
  send(): void;
  talk(): void;
  call(): void;
  reach(): void;
  disconnect(): void;
}) {
  const [renaming, setRenaming] = useState<string>();
  const [asking, setAsking] = useState(false);
  const [noting, setNoting] = useState(false);
  const top = useRef<HTMLHeadingElement>(null);
  useEffect(() => top.current?.focus(), []);
  const what = d.phone ? "phone" : "computer";
  const { label, detail, code, tier } = standing(d.id);
  const may = bloop.talk?.may(d.id);
  const news = may ? bloop.talk!.store.unread(d.id) : 0;
  return (
    <main className="about">
      <div className="line">
        <button className="icon back" aria-label="Back" onClick={back}>
          <ChevronLeft />
        </button>
        <span className="grow">
          <h1 className="clip" ref={top} tabIndex={-1}>
            {d.name}
          </h1>
          <Status bloop={bloop} d={d} />
        </span>
      </div>

      <section className="group" aria-label="What you can do">
        <button className="entry" onClick={send}>
          <ArrowUpFromLine aria-hidden />
          <span className="grow">Send photos or files</span>
          <ChevronRight className="go" aria-hidden />
        </button>
        {may ? (
          <button
            className="entry"
            data-talk={d.id}
            aria-label={`Messages with ${d.name}${news ? `, ${news} new` : ""}`}
            onClick={talk}
          >
            <MessageSquare aria-hidden />
            <span className="grow">Messages</span>
            {news > 0 ? (
              <span className="badge">{news}</span>
            ) : (
              <ChevronRight className="go" aria-hidden />
            )}
          </button>
        ) : (
          <button
            className="entry"
            aria-label={`Send a note to ${d.name}`}
            aria-expanded={noting}
            onClick={() => setNoting(!noting)}
          >
            <MessageSquare aria-hidden />
            <span className="grow">Send a quick note</span>
          </button>
        )}
        {noting && !may && (
          <NoteBox
            to={d.name}
            send={(text) => bloop.note(d.id, text)}
            onClose={() => setNoting(false)}
          />
        )}
        {bloop.interact && !d.phone && (
          <button
            className="entry"
            aria-label={`Call ${d.name}`}
            onClick={call}
          >
            <Phone aria-hidden />
            <span className="grow">Call</span>
            <ChevronRight className="go" aria-hidden />
          </button>
        )}
        {bloop.reach && !d.phone && (
          <button
            className="entry"
            aria-label={`Reach ${d.name}`}
            onClick={reach}
          >
            <Monitor aria-hidden />
            <span className="grow">Reach</span>
            <ChevronRight className="go" aria-hidden />
          </button>
        )}
      </section>

      <section className="group" aria-label={`About this ${what}`}>
        <div className="entry">
          <span className="grow">
            <small className="trust" data-tier={tier}>
              {label} · Code {code}
            </small>
            <small>{detail}</small>
            <small className="seen">{lastSeen(d.seen, Date.now())}</small>
          </span>
        </div>
        {renaming !== undefined ? (
          <form
            className="entry rename"
            onSubmit={(e) => {
              e.preventDefault();
              bloop.rename(d.id, renaming);
              setRenaming(undefined);
            }}
          >
            <input
              type="text"
              className="grow"
              autoFocus
              value={renaming}
              maxLength={60}
              aria-label={`Name for this ${what}`}
              onChange={(e) => setRenaming(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setRenaming(undefined);
              }}
            />
            <span className="pair">
              <button
                type="button"
                aria-label="Cancel rename"
                onClick={() => setRenaming(undefined)}
              >
                Cancel
              </button>
              <button className="primary" type="submit" aria-label="Save name">
                Save
              </button>
            </span>
          </form>
        ) : (
          <button
            className="entry"
            aria-label={`Rename ${d.name}`}
            onClick={() => setRenaming(d.name)}
          >
            <Pencil aria-hidden />
            <span className="grow">Rename</span>
          </button>
        )}
        {asking ? (
          <div
            className="entry confirm"
            // A different key, so the confirm button is a fresh element
            // and autoFocus moves focus to it, not a reused row button.
            key="confirm"
            role="group"
            aria-label={`Disconnect ${d.name}?`}
            onKeyDown={(e) => {
              if (e.key === "Escape") setAsking(false);
            }}
          >
            <p>
              Disconnect <strong className="clip">{d.name}</strong>? You can
              connect it again with a new code.
              {may && " Your messages with it go from this phone."}
            </p>
            <span className="pair">
              <button
                type="button"
                aria-label={`Keep ${d.name}`}
                onClick={() => setAsking(false)}
              >
                Keep
              </button>
              <button
                className="danger"
                autoFocus
                aria-label={`Confirm disconnect ${d.name}`}
                onClick={disconnect}
              >
                Disconnect
              </button>
            </span>
          </div>
        ) : (
          <button
            className="entry bad"
            aria-label={`Disconnect ${d.name}`}
            onClick={() => setAsking(true)}
          >
            <Unplug aria-hidden />
            <span className="grow">Disconnect</span>
          </button>
        )}
      </section>
    </main>
  );
}
