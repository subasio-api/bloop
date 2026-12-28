// The Friends & Devices list. It has no Tauri dependency, so tests can render
// it from a mocked snapshot. Every rule lives in the core and in people-rules;
// this only shows what the core reports and sends one change at a time.
import { Monitor, Smartphone } from "lucide-react";
import { routeLabel } from "./route";
import {
  DAY,
  EXPIRY_CHOICES,
  GIB,
  alertActions,
  badges,
  canPauseHold,
  holdLimits,
  mute,
  pauseHold,
  quotaChoices,
  remove,
  revoke,
  switches,
  toggle,
  type PermKey,
} from "./people-rules";

export type Perms = {
  auto_accept: boolean;
  away_hold: boolean;
  /** Bloop Message; shown and used only while that is on. */
  message?: boolean;
  /** Calls; shown and used only while Bloop Interact is on. */
  interact?: boolean;
};
export type Tier = "guest" | "own" | "known" | "trusted";
export type PersonDevice = {
  key: string;
  name: string;
  kind: "computer" | "phone";
  caps: string[];
  reach: "unknown" | "online" | "away" | "offline";
  last_seen: number;
  replaces: string | null;
};
export type Person = {
  id: string;
  name: string;
  color: string;
  notes: string;
  root: string | null;
  root_claim: string | null;
  tier: Tier;
  perms: Perms;
  effective: Perms;
  offered: Perms;
  muted: boolean;
  hold_paused: boolean;
  hold_quota: number;
  hold_expiry_ms: number;
  /** They may see when I am writing to them. */
  typing?: boolean;
  /** They may see when I have read their messages. */
  receipts?: boolean;
  devices: PersonDevice[];
  last_seen: number;
  /** Notices for devices running a release below the supported minimum. */
  outdated?: string[];
  /** The keys of those devices; the relay allowlist leaves them out. */
  outdated_keys?: string[];
};
export type KeyChange = {
  what: "device" | "root";
  person: string;
  name: string;
  old: string;
  new: string;
};
export type PeopleView = {
  people: Person[];
  alerts: KeyChange[];
  hold_total: number;
};

export const size = (n: number) => {
  const i = Math.min(4, Math.floor(Math.log10(Math.max(n, 1)) / 3));
  return (
    (n / 1000 ** i).toFixed(i ? 1 : 0) + " " + ["B", "KB", "MB", "GB", "TB"][i]
  );
};
/** The four groups a person compares. This computer's own ID comes in groups
 *  already, other ones as keys; both read alike. */
export const safety = (id: string) =>
  id
    .replace(/\s/g, "")
    .slice(0, 16)
    .toUpperCase()
    .match(/.{1,4}/g)
    ?.join(" ") ?? "";
export const plural = (n: number, one: string) =>
  `${n} ${one}${n === 1 ? "" : "s"}`;

/** A live reachability check, as the snapshot reports it. */
export type Reachability = {
  state: "Checking" | "Reachable" | "Unreachable";
  route: string;
};

/** "3 minutes ago" style text for a past time. */
export function ago(ms: number, now: number): string {
  const s = Math.max(0, Math.floor((now - ms) / 1000));
  if (s < 60) return "just now";
  const units: [number, string][] = [
    [60 * 60 * 24, "day"],
    [60 * 60, "hour"],
    [60, "minute"],
  ];
  for (const [n, one] of units)
    if (s >= n) return `${plural(Math.floor(s / n), one)} ago`;
  return "just now";
}

/** One short phrase for whether a device can be reached. A live check wins;
 *  while one is running, or none has run, the stored last-seen time is used.
 *  This is shown only. It grants nothing. */
export function reachText(
  d: Pick<PersonDevice, "last_seen">,
  live: Reachability | undefined,
  now: number,
): string {
  if (live?.state === "Reachable")
    return "Reachable now" + (live.route ? ` · ${routeLabel(live.route)}` : "");
  const last = d.last_seen > 0 ? `Last seen ${ago(d.last_seen, now)}` : "Not seen yet";
  return live?.state === "Unreachable" ? `Not reachable · ${last}` : last;
}

export const TIERS:[Tier, string, string][] = [
  ["own", "My device", "Fast handoff. Files can wait for one-click save."],
  ["trusted", "Trusted friend", "Can leave files while you’re away, if allowed."],
  ["known", "Known contact", "Asks every time. Notes and previews allowed."],
  ["guest", "One-time guest", "Always asks. Nothing else."],
];
export const PERMS: [PermKey, string][] = [
  ["auto_accept", "auto-accept"],
  ["away_hold", "away-hold"],
];
const PERM_TEXT: Record<PermKey, string> = {
  auto_accept: "Accept files automatically",
  away_hold: "Hold files while I’m away",
};

export function People({
  view,
  change,
  presence = {},
  now = Date.now(),
  messages = false,
  calls = false,
}: {
  view: PeopleView;
  /** Bloop Message is on, so its choices per person are offered. */
  messages?: boolean;
  /** Whether Bloop Interact is on, so calls can be allowed. */
  calls?: boolean;
  change: (action: Record<string, unknown>) => Promise<boolean>;
  presence?: Record<string, Reachability>;
  now?: number;
}) {
  const quotas = quotaChoices(view.hold_total);
  const expiries = EXPIRY_CHOICES;
  return (
    <>
      {view.alerts.map((a) => (
        <aside role="alert" key={a.what + a.new}>
          <strong>
            {a.what === "root"
              ? `${a.name}’s identity changed`
              : `New key for a device named like ${a.name}’s`}
          </strong>
          <small>
            {a.what === "root"
              ? "Their permissions are paused until you decide. "
              : "It gets no trust until you confirm it is the same device. "}
            Was <code>{safety(a.old)}</code>, now <code>{safety(a.new)}</code>.
            Check with them in person or by phone.
          </small>
          <div className="device-tools">
            <button onClick={() => change(alertActions(a).confirm)}>
              It’s the same {a.what === "root" ? "person" : "device"}
            </button>
            <button onClick={() => change(alertActions(a).reject)}>
              {a.what === "root" ? "Keep the old identity" : "It’s someone else"}
            </button>
          </div>
        </aside>
      ))}
      <h3>People</h3>
      {!view.people.length && (
        <small>Nobody saved yet. Connect a device to add someone.</small>
      )}
      {view.people.map((p) => {
        const tier = TIERS.find(([t]) => t === p.tier);
        const others = view.people.filter((o) => o.id !== p.id);
        return (
          <div className="contact person" key={p.id}>
            <div className="line">
              <div className="grow">
                <strong>{p.name}</strong>
                <small>
                  {tier?.[1]} · {plural(p.devices.length, "device")}
                  {badges(p).map((b) => ` · ${b}`)}
                </small>
                {(p.outdated ?? []).map((n) => (
                  <small role="status" className="outdated" key={n}>
                    {n}
                  </small>
                ))}
              </div>
              <button
                aria-pressed={p.muted}
                onClick={() => change(mute(p.id, p.muted))}
              >
                {p.muted ? "Unmute" : "Mute"}
              </button>
              {canPauseHold(p) && (
                <button
                  aria-pressed={p.hold_paused}
                  onClick={() => change(pauseHold(p.id, p.hold_paused))}
                >
                  {p.hold_paused ? "Resume holding" : "Pause holding"}
                </button>
              )}
            </div>
            <details>
              <summary>Trust and devices</summary>
              <label>
                <span>
                  Trust
                  <small>{tier?.[2]}</small>
                </span>
                <select
                  aria-label={`Trust for ${p.name}`}
                  value={p.tier}
                  onChange={(e) =>
                    change({ do: "tier", person: p.id, tier: e.target.value })
                  }
                >
                  {TIERS.map(([t, name]) => (
                    <option key={t} value={t}>
                      {name}
                    </option>
                  ))}
                </select>
              </label>
              {switches(p, PERMS).map((s) => (
                <label key={s.key}>
                  {PERM_TEXT[s.key]}
                  <input
                    type="checkbox"
                    checked={s.on}
                    disabled={s.locked}
                    onChange={() => {
                      const a = toggle(p.id, s);
                      if (a) void change(a);
                    }}
                  />
                </label>
              ))}
              {messages && p.offered.message && (
                <MessageChoices p={p} change={change} />
              )}
              {calls && p.offered.interact && (
                <label>
                  Calls
                  <input
                    type="checkbox"
                    checked={!!p.perms.interact}
                    disabled={!!p.root_claim}
                    onChange={() =>
                      change({
                        do: "permission",
                        person: p.id,
                        perm: "interact",
                        on: !p.perms.interact,
                      })
                    }
                  />
                </label>
              )}
              {p.offered.away_hold && (
                <div className="device-tools">
                  <select
                    aria-label={`Space for ${p.name}’s held files`}
                    value={p.hold_quota}
                    onChange={(e) =>
                      change(
                        holdLimits(
                          p.id,
                          { quota: p.hold_quota, expiry_ms: p.hold_expiry_ms },
                          { quota: Number(e.target.value) },
                        ),
                      )
                    }
                  >
                    {!quotas.includes(p.hold_quota) && (
                      <option value={p.hold_quota}>{size(p.hold_quota)}</option>
                    )}
                    {quotas.map((q) => (
                      <option key={q} value={q}>
                        Hold up to {q < GIB ? "512 MB" : `${q / GIB} GB`}
                      </option>
                    ))}
                  </select>
                  <select
                    aria-label={`How long ${p.name}’s held files are kept`}
                    value={p.hold_expiry_ms}
                    onChange={(e) =>
                      change(
                        holdLimits(
                          p.id,
                          { quota: p.hold_quota, expiry_ms: p.hold_expiry_ms },
                          { expiry_ms: Number(e.target.value) },
                        ),
                      )
                    }
                  >
                    {!expiries.includes(p.hold_expiry_ms) && (
                      <option value={p.hold_expiry_ms}>
                        {Math.round(p.hold_expiry_ms / DAY) || "<1"} days
                      </option>
                    )}
                    {expiries.map((ms) => (
                      <option key={ms} value={ms}>
                        Keep {plural(ms / DAY, "day")}
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <ul className="person-devices">
                {p.devices.map((d) => (
                  <li key={d.key}>
                    <div className="grow">
                      {d.kind === "phone" ? <Smartphone /> : <Monitor />}{" "}
                      {d.name}
                      <small>
                        <code>{safety(d.key)}</code>
                        {d.replaces && " · New key, not trusted yet"}
                        {d.caps.length > 0 && ` · ${d.caps.join(", ")}`}
                        {` · ${reachText(d, presence[d.key], now)}`}
                      </small>
                    </div>
                    <div className="device-tools">
                      {!d.replaces && others.length > 0 && (
                        <select
                          aria-label={`Move ${d.name} to another person`}
                          value=""
                          onChange={(e) =>
                            e.target.value &&
                            change({
                              do: "link",
                              key: d.key,
                              person: e.target.value,
                            })
                          }
                        >
                          <option value="">Belongs to…</option>
                          {others.map((o) => (
                            <option key={o.id} value={o.id}>
                              {o.name}
                            </option>
                          ))}
                        </select>
                      )}
                      {!d.replaces && p.devices.length > 1 && (
                        <button
                          onClick={() => change({ do: "split", key: d.key })}
                        >
                          Separate
                        </button>
                      )}
                      <button onClick={() => change(revoke(d.key))}>
                        Revoke
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
              <form
                key={p.name + p.notes}
                onSubmit={(e) => {
                  e.preventDefault();
                  const data = new FormData(e.currentTarget);
                  const name = String(data.get("name") ?? "").trim();
                  const notes = String(data.get("notes") ?? "");
                  void (async () => {
                    if (name && name !== p.name)
                      await change({ do: "rename", person: p.id, name });
                    if (notes !== p.notes)
                      await change({ do: "notes", person: p.id, notes });
                  })();
                }}
              >
                <input
                  name="name"
                  aria-label={`Name for ${p.name}`}
                  maxLength={48}
                  defaultValue={p.name}
                />
                <textarea
                  name="notes"
                  aria-label={`Notes about ${p.name}`}
                  placeholder="Notes, only on this computer"
                  maxLength={1000}
                  defaultValue={p.notes}
                />
                <button>Apply</button>
              </form>
              <button className="wide" onClick={() => change(remove(p.id))}>
                Remove {p.name}
              </button>
              <small>
                Removing forgets every device. They can connect again later;
                Revoke declines a device from now on.
              </small>
            </details>
          </div>
        );
      })}
    </>
  );
}

/** What a trusted friend may do and see with Bloop Message. The last two tell
 *  them something about you, so both start off. */
function MessageChoices({
  p,
  change,
}: {
  p: Person;
  change: (action: Record<string, unknown>) => Promise<boolean>;
}) {
  const row = (text: string, on: boolean, action: Record<string, unknown>) => (
    <label>
      {text}
      <input
        type="checkbox"
        checked={on}
        disabled={!!p.root_claim}
        onChange={() => change({ ...action, person: p.id, on: !on })}
      />
    </label>
  );
  return (
    <>
      {row("Messages", !!p.perms.message, {
        do: "permission",
        perm: "message",
      })}
      {p.perms.message && (
        <>
          {row(`Let ${p.name} see when I’m writing`, !!p.typing, {
            do: "typing",
          })}
          {row(`Let ${p.name} see when I’ve read messages`, !!p.receipts, {
            do: "receipts",
          })}
        </>
      )}
    </>
  );
}
