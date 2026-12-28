// The places of the window beside Send: Messages, Calls and Reach. Each says
// what it is for and what the other device has to do, has its switch, and
// lists who it works with, so that turning one on leads somewhere.
import { useState, type ReactNode } from "react";
import {
  ArrowUpFromLine,
  MessageCircle,
  Monitor,
  Phone,
  Smartphone,
  type LucideIcon,
} from "lucide-react";
import { moduleChange, OFF, WORDS, type ModuleName } from "./module-switches";
import { callable } from "./call-view";
import { ReachRoom } from "./reach-room";
import { liveOnes, reachable } from "./reach-view";
import type { Model } from "./model";
import type { Person } from "./people-view";

export type Place = "send" | ModuleName;
const ICONS: Record<Place, LucideIcon> = {
  send: ArrowUpFromLine,
  message: MessageCircle,
  interact: Phone,
  reach: Monitor,
};
const STEPS: Record<ModuleName, string[]> = {
  message: [
    "Turn Messages on here.",
    "On the other device, open Bloop, go to Messages and turn it on there too.",
    "Pick a person here and write. A message waits until their device is back.",
  ],
  interact: [
    "Turn Calls on here.",
    "On the other computer or phone, open Bloop, go to Calls and turn it on there too.",
    "Allow each other, then press Call. During a call you can show one window.",
  ],
  reach: [
    "Turn Reach on here.",
    "Choose Allow beside your phone or your other computer.",
    "There, open Bloop, go to Reach, turn it on and open this computer. Unlock it, then type a command or say what you want done.",
  ],
};

const offers = (app: Model, name: ModuleName) =>
  !!app.snap?.modules?.includes(name);
const isOn = ({ snap }: Model, name: ModuleName) =>
  name === "message"
    ? !!snap?.messages
    : name === "interact"
      ? !!snap?.call
      : !!snap?.reach;

export function Places({ app }: { app: Model }) {
  const { snap, place, go } = app;
  const all = (["message", "interact", "reach"] as const).filter((m) =>
    offers(app, m),
  );
  if (!all.length) return null;
  const unread = Object.values(snap?.messages?.unread ?? {}).reduce(
    (a, b) => a + b,
    0,
  );
  return (
    <nav className="places" aria-label="Bloop">
      {(["send", ...all] as Place[]).map((p) => {
        const Icon = ICONS[p];
        const name = p === "send" ? "Send" : WORDS[p][0];
        const live = p === "reach" && liveOnes(snap?.reach).length > 0;
        const count = p === "message" ? unread : 0;
        return (
          <button
            key={p}
            aria-current={place === p ? "page" : undefined}
            aria-label={
              count ? `${name}, ${count} new` : live ? `${name}, live` : name
            }
            onClick={() => go(p)}
          >
            <Icon />
            {name}
            {count > 0 && <span className="count">{count}</span>}
            {live && <i className="live" />}
          </button>
        );
      })}
    </nav>
  );
}

function Steps({ of }: { of: ModuleName }) {
  return (
    <ol className="steps">
      {STEPS[of].map((s) => (
        <li key={s}>{s}</li>
      ))}
    </ol>
  );
}

/** One of them: how it works while it is off, who it works with while on. */
export function Feature({ app, of }: { app: Model; of: ModuleName }) {
  const { act } = app;
  const [inside, setInside] = useState<string>();
  const [title, detail] = WORDS[of];
  const Icon = ICONS[of];
  if (!isOn(app, of))
    return (
      <section className="intro" aria-label={title}>
        <Icon />
        <h2>{title}</h2>
        <p>{detail}</p>
        <Steps of={of} />
        {app.prefs?.modules?.[of] ? (
          <p role="status">
            {title} is turned on, but it did not start. Restart Bloop.
          </p>
        ) : (
          <button
            className="primary"
            onClick={() => act("module", moduleChange(of, true))}
          >
            Turn on {title}
          </button>
        )}
      </section>
    );
  if (inside !== undefined && of === "reach")
    return (
      <ReachRoom
        key={inside}
        id={inside}
        name={inside ? app.deviceName(inside) : "This computer"}
        back={() => setInside(undefined)}
      />
    );
  return (
    <section className="feature" aria-label={title}>
      <div className="line heading">
        <div className="grow">
          <h2>{title}</h2>
          <small>{detail.replace(OFF, "")}</small>
        </div>
      </div>
      {of === "message" ? (
        <Messages app={app} />
      ) : of === "interact" ? (
        <Calls app={app} />
      ) : (
        <Reaches app={app} open={setInside} />
      )}
      <details>
        <summary>How it works</summary>
        <Steps of={of} />
        <button
          className="plain"
          onClick={() => act("module", moduleChange(of, false))}
        >
          Turn off {title}
        </button>
      </details>
    </section>
  );
}

function Row({
  icon: Icon,
  name,
  children,
  action,
}: {
  icon: LucideIcon;
  name: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <li className="row">
      <Icon />
      <div className="grow">
        <strong className="clip">{name}</strong>
        <small>{children}</small>
      </div>
      {action}
    </li>
  );
}
/** Nobody it could work with is saved yet. */
const Nobody = ({
  children,
  action,
}: {
  children: ReactNode;
  action: ReactNode;
}) => (
  <div className="empty">
    <div className="grow">
      <small>{children}</small>
    </div>
    {action}
  </div>
);
const allow = (app: Model, p: Person, perm: "message" | "interact") => (
  <button
    className="primary"
    aria-label={`Allow ${perm === "message" ? "messages with" : "calls with"} ${p.name}`}
    onClick={() =>
      app.act(
        "people",
        JSON.stringify({ do: "permission", person: p.id, perm, on: true }),
      )
    }
  >
    Allow
  </button>
);
const connect = (app: Model) => (
  <button onClick={() => app.open("Connect a device")}>Connect a device</button>
);
const manage = (app: Model) => (
  <button onClick={() => app.open("Devices")}>Manage</button>
);

function Messages({ app }: { app: Model }) {
  const { snap, phoneIds, openMessages, presenceLabel } = app;
  const people = snap?.people?.people ?? [];
  if (!people.length)
    return (
      <Nobody action={connect(app)}>
        Connect a device first. Then you can write to it here.
      </Nobody>
    );
  return (
    <ul className="rows">
      {people.map((p) => {
        const devices = p.devices.filter((d) => !d.replaces);
        const phone = devices.some(
          (d) => d.kind === "phone" || phoneIds.has(d.key),
        );
        const unread = snap?.messages?.unread[p.id] ?? 0;
        const may = p.effective.message;
        return (
          <Row
            key={p.id}
            icon={phone ? Smartphone : Monitor}
            name={p.name}
            action={
              may ? (
                <button
                  aria-label={
                    `Messages with ${p.name}` +
                    (unread ? `, ${unread} new` : "")
                  }
                  onClick={() => openMessages(p.id)}
                >
                  <MessageCircle /> Open
                  {unread > 0 && <span className="count">{unread}</span>}
                </button>
              ) : p.offered.message ? (
                allow(app, p, "message")
              ) : (
                manage(app)
              )
            }
          >
            {may
              ? snap?.messages?.typing.includes(p.id)
                ? "Writing…"
                : devices.map((d) => presenceLabel(d.key)).join(" · ")
              : p.offered.message
                ? "Not allowed to write to you yet"
                : "Only your own devices and trusted friends can write"}
          </Row>
        );
      })}
    </ul>
  );
}

function Calls({ app }: { app: Model }) {
  const { snap, phoneIds, act, deviceName, presenceLabel } = app;
  const all = snap?.people?.people;
  const busy = !!snap?.call?.now && snap.call.now.state !== "ended";
  const rows = (all ?? []).flatMap((p) =>
    p.devices.filter((d) => !d.replaces).map((d) => ({ p, d })),
  );
  if (!rows.length)
    return (
      <Nobody action={connect(app)}>
        Connect a computer or a phone first. Then you can call from here.
      </Nobody>
    );
  return (
    <ul className="rows">
      {rows.map(({ p, d }) => {
        const phone = d.kind === "phone" || phoneIds.has(d.key);
        return (
          <Row
            key={d.key}
            icon={phone ? Smartphone : Monitor}
            name={deviceName(d.key)}
            action={
              callable(all, phoneIds, d.key) ? (
                <button
                  className="primary"
                  aria-label={`Call ${deviceName(d.key)}`}
                  disabled={busy}
                  onClick={() => act("call", d.key)}
                >
                  <Phone /> Call
                </button>
              ) : p.effective.interact ? null : p.offered.interact ? (
                allow(app, p, "interact")
              ) : (
                manage(app)
              )
            }
          >
            {p.effective.interact
              ? phone
                ? "It can call this computer. A phone can’t be called yet."
                : presenceLabel(d.key)
              : p.offered.interact
                ? "Not allowed to call you yet"
                : "Only your own devices and trusted friends can call"}
          </Row>
        );
      })}
    </ul>
  );
}

function Reaches({
  app,
  open,
}: {
  app: Model;
  /** Opens the conversation with a computer, this one if the id is empty. */
  open: (id: string) => void;
}) {
  const { snap, act, phoneIds, openReach, deviceName, presenceLabel } = app;
  const all = snap?.people?.people;
  const devices = (all ?? [])
    .flatMap((p) => p.devices)
    .filter((d) => !d.replaces)
    .map((d) => ({ ...d, phone: d.kind === "phone" || phoneIds.has(d.key) }));
  return (
    <>
      <ul className="rows">
        <Row
          icon={Monitor}
          name="This computer"
          action={
            <button
              className="primary"
              aria-label="Open this computer"
              onClick={() => open("")}
            >
              Open
            </button>
          }
        >
          Run commands, open a terminal, or tell the AI what to do
        </Row>
        {devices.map((d) => {
          const name = deviceName(d.key);
          const mine = reachable(all, d.key);
          const now = snap?.reach?.devices.find((x) => x.key === d.key);
          const may = now?.leases.some((l) => l.may === "all");
          return (
            <Row
              key={d.key}
              icon={d.phone ? Smartphone : Monitor}
              name={name}
              action={
                !mine ? (
                  manage(app)
                ) : (
                  <>
                    {!d.phone && (
                      <button
                        aria-label={`Open ${name}`}
                        onClick={() => open(d.key)}
                      >
                        Open
                      </button>
                    )}
                    <button
                      aria-label={`Reach for ${name}`}
                      onClick={() => openReach(d.key)}
                    >
                      Details
                    </button>
                    {!may && (
                      <button
                        className={d.phone ? "primary" : ""}
                        aria-label={`Allow ${name}`}
                        onClick={() =>
                          act(
                            "reach-allow",
                            JSON.stringify({ id: d.key, may: "all" }),
                          )
                        }
                      >
                        Allow
                      </button>
                    )}
                  </>
                )
              }
            >
              {!mine
                ? "Only your own devices may do this. Mark it as yours under Manage."
                : now?.open
                  ? "Uses this computer now"
                  : may
                    ? "May use this computer until you turn it off"
                    : d.phone
                      ? "May not use this computer yet"
                      : `${presenceLabel(d.key)} · May not use this computer`}
            </Row>
          );
        })}
      </ul>
      {!devices.length && (
        <Nobody
          action={
            <button onClick={app.openConnectPhone}>Connect a phone</button>
          }
        >
          Connect your phone or another computer to use this one from there.
        </Nobody>
      )}
      <small>
        Allow lets a device run commands, use windows, open apps and give tasks
        here, after you unlock it there with your face, fingerprint or password.
      </small>
    </>
  );
}
