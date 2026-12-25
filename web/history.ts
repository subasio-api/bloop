// The phone's list of recent transfers. Pure rules, free of the DOM and the
// engine, so they can be checked without a browser page.
//
// Only a description is kept: direction, which computer, file names, total
// size, how it ended and when, the route it took, and the transfer's id so a
// reply can name it. File contents are never stored here, and neither the note
// nor reply text is kept: the phone shows them during this visit and then lets
// go (see reply.tsx). Entries for a computer go when it is disconnected.

/** How many finished transfers the phone remembers. */
export const KEEP = 20;
/** The routes the phone can tell apart. */
const ROUTES = ["Direct", "Personal relay", "Relay"] as const;
export type Route = (typeof ROUTES)[number];

/** The route of a finished transfer, from what the engine reported. Nothing
    when it never said. `personal` marks one of the owner's own relays; an
    older engine never sets it, and such a relay reads as "Relay". */
export const routeOf = (
  direct: boolean | undefined,
  personal?: boolean,
): Route | undefined =>
  direct === undefined
    ? undefined
    : direct
      ? "Direct"
      : personal === true
        ? "Personal relay"
        : "Relay";

/** How the details of an entry name its route. */
export const routeWords = (route: Route) =>
  ({
    Direct: "Direct connection",
    "Personal relay": "Through your personal relay",
    Relay: "Through a relay",
  })[route];
/** How many file names one entry keeps; the rest are only counted. */
export const NAMES = 20;

const ENDINGS = ["Complete", "Failed", "Canceled", "Declined"] as const;
export type Ending = (typeof ENDINGS)[number];

export type Past = {
  id: string;
  /** Milliseconds since 1970, when it ended. */
  at: number;
  sending: boolean;
  /** The computer's ID, and its name at the time. */
  device: string;
  name: string;
  names: string[];
  count: number;
  total: number;
  state: Ending;
  /** How it travelled, when known. */
  route?: Route;
  /** The transfer's id as the engine reported it (64 lowercase hex), so a
      reply can name it. A fingerprint of the file list, never contents. */
  re?: string;
};
const TRANSFER = /^[0-9a-f]{64}$/;

/** Whether a transfer that has ended belongs in the list: every send that
    ended, and received transfers that arrived. A request the person declined
    or that never arrived leaves nothing behind. */
export const worth = (t: { state: string; sending: boolean }) =>
  t.sending
    ? (ENDINGS as readonly string[]).includes(t.state)
    : t.state === "Complete";

/** Describes an ended transfer for the list. */
export function describe(
  t: {
    id: string;
    state: string;
    sending: boolean;
    total?: number;
  },
  device: { id: string; name: string },
  names: string[],
  at: number,
  extra: { route?: Route; re?: string } = {},
): Past | undefined {
  if (!worth(t)) return undefined;
  return {
    ...(extra.route && { route: extra.route }),
    ...(typeof extra.re === "string" &&
      TRANSFER.test(extra.re) && { re: extra.re }),
    id: t.id,
    at,
    sending: t.sending,
    device: device.id,
    name: device.name.slice(0, 50),
    names: names.slice(0, NAMES).map((n) => n.slice(0, 255)),
    count: names.length,
    total: Math.max(0, t.total ?? 0),
    state: t.state as Ending,
  };
}

/** Adds an entry first. The same transfer is never listed twice, and the
    oldest fall off past `KEEP`. */
export const record = (list: Past[], entry: Past): Past[] =>
  [entry, ...list.filter((p) => p.id !== entry.id)].slice(0, KEEP);

/** Drops everything about a computer that was disconnected. */
export const without = (list: Past[], device: string): Past[] =>
  list.filter((p) => p.device !== device);

const text = (v: unknown, max: number): v is string =>
  typeof v === "string" && v.length > 0 && v.length <= max;
const number = (v: unknown): v is number =>
  typeof v === "number" && Number.isFinite(v) && v >= 0;

/** Reads what was stored, keeping only well-formed entries, so a damaged or
    older store shows a shorter list instead of breaking the page. */
export function load(stored: unknown): Past[] {
  if (!Array.isArray(stored)) return [];
  const seen = new Set<string>();
  const out: Past[] = [];
  for (const p of stored as Partial<Past>[]) {
    if (
      !p ||
      typeof p !== "object" ||
      !text(p.id, 200) ||
      seen.has(p.id) ||
      !number(p.at) ||
      typeof p.sending !== "boolean" ||
      !text(p.device, 200) ||
      !text(p.name, 50) ||
      !Array.isArray(p.names) ||
      !p.names.length ||
      p.names.length > NAMES ||
      !p.names.every((n) => text(n, 255)) ||
      !number(p.count) ||
      !Number.isInteger(p.count) ||
      p.count < p.names.length ||
      !number(p.total) ||
      !(ENDINGS as readonly unknown[]).includes(p.state)
    )
      continue;
    seen.add(p.id);
    const route = (ROUTES as readonly unknown[]).includes(p.route)
      ? p.route
      : undefined;
    const re =
      typeof p.re === "string" && TRANSFER.test(p.re) ? p.re : undefined;
    out.push({
      ...(route && { route }),
      ...(re && { re }),
      id: p.id,
      at: p.at,
      sending: p.sending,
      device: p.device,
      name: p.name,
      names: [...p.names],
      count: p.count,
      total: p.total,
      state: p.state as Ending,
    });
    if (out.length === KEEP) break;
  }
  return out;
}

/** What "Send again" can do for an entry: repeat it with the files still
    held from this visit, ask for the files again (the phone forgets picked
    files when Bloop closes), or nothing, for received transfers and
    computers no longer saved. */
export function again(
  p: Past,
  saved: string[],
  held: (id: string) => boolean,
): "repeat" | "pick" | "none" {
  if (!p.sending || !saved.includes(p.device)) return "none";
  return held(p.id) ? "repeat" : "pick";
}

/** Whether the computer behind an entry can be reached now, in a word, for
    the list. Nothing for a computer no longer saved. A slow route still
    counts as online: the computers list says it is slow. */
export function presence(
  p: Pick<Past, "device">,
  saved: string[],
  state: (id: string) => string,
): { label: "Online" | "Offline" | "Checking…"; ok: boolean } | undefined {
  if (!saved.includes(p.device)) return undefined;
  const s = state(p.device);
  if (s === "Direct" || s === "Personal relay" || s === "Relay")
    return { label: "Online", ok: true };
  if (s === "Away") return { label: "Offline", ok: false };
  return { label: "Checking…", ok: false };
}

/** Whether an entry belongs to a computer that is no longer saved, for
    instance one removed in another tab. Such an entry stays readable but
    cannot be sent again, and the list says why. */
export const removed = (p: Pick<Past, "device">, saved: string[]) =>
  !saved.includes(p.device);

/** The title of an entry, as on the live list. */
export const title = (p: Pick<Past, "names" | "count">) =>
  p.count <= 1 ? p.names[0] : `${p.names[0]} and ${p.count - 1} more`;

/** The line under an entry's title. */
export function summary(p: Past, when: string) {
  const what = p.sending
    ? {
        Complete: `Sent to ${p.name}`,
        Failed: `Did not reach ${p.name}`,
        Canceled: `Canceled, to ${p.name}`,
        Declined: `${p.name} declined`,
      }[p.state]
    : `From ${p.name}`;
  return `${what} · ${when}`;
}

/** The last-seen line of a computer row. Old entries have no time yet. */
export function lastSeen(
  seen: number | undefined,
  now: number,
  locale?: string,
) {
  if (typeof seen !== "number" || !Number.isFinite(seen) || seen <= 0)
    return "Last seen: not yet";
  if (seen > now) return "Last seen just now";
  if (now - seen < 60_000) return "Last seen just now";
  return `Last seen ${when(seen, now, locale)}`;
}

/** A short time: the clock today, otherwise the day. */
export function when(at: number, now: number, locale?: string) {
  const d = new Date(at);
  const same = new Date(now).toDateString() === d.toDateString();
  return same
    ? d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString(locale, { day: "numeric", month: "short" });
}
