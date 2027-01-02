// Whom one can write to: people, and groups of them. Both look the same to
// the conversation that shows them. No window is needed to test this.
import {
  following,
  standing,
  type Delivery,
  type GroupView,
  type Message,
  type Overview,
  type Standing,
} from "./message-rules";
import { expiryText } from "./people-rules";
import type { Person } from "./people-view";

export type Talk = {
  /** What the core knows it by. */
  id: string;
  name: string;
  /** Somebody else's device is there now. */
  there: boolean;
  muted: boolean;
  unread: number;
  allowed: boolean;
  /** The names of those who are writing. */
  typing: string[];
  person?: Person;
  group?: GroupView;
  /** Who is behind a device. */
  named(device: string): string;
  /** In whose hands a message or a file is, where nobody is named. */
  others: string;
  stands(to: Delivery[], now: number): Standing;
  follows(m: Pick<Message, "gone" | "follows">): string;
};
/** As much of a saved person as names need. A phone has only computers. */
type Known = { name: string; devices: { key: string; replaces?: unknown }[] };
type Presence = Record<string, { state: string }> | undefined;
const isThere = (presence: Presence, device: string) =>
  presence?.[device]?.state === "Reachable";

export const present = (presence: Presence, p: Person) =>
  p.devices.some((d) => isThere(presence, d.key));

export const list = (names: string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;

export function withPerson(
  p: Person,
  mail: Overview,
  presence: Presence,
): Talk {
  return {
    id: p.id,
    name: p.name,
    there: present(presence, p),
    muted: p.muted,
    unread: mail.unread[p.id] ?? 0,
    allowed: !!p.effective.message,
    typing: mail.typing.includes(p.id) ? [p.name] : [],
    person: p,
    named: (device) => (device ? p.name : "You"),
    others: p.name,
    stands: (to, now) => standing(to, p.name, now),
    follows: (m) => following(m, p.name),
  };
}

export type Member = {
  /** This person's own name for them, where they are saved. */
  name: string;
  devices: string[];
  me: boolean;
  maker: boolean;
  left: boolean;
  there: boolean;
};
export const members = (
  g: GroupView,
  people: Known[],
  presence: Presence,
): Member[] =>
  g.people.map((m) => {
    const saved = people.find((p) =>
      p.devices.some((d) => !d.replaces && m.devices.includes(d.key)),
    );
    return {
      ...m,
      name: m.me ? "You" : (saved?.name ?? m.name),
      there:
        m.me ||
        m.devices.some((d) => g.there.includes(d) || isThere(presence, d)),
    };
  });

export function inGroup(
  g: GroupView,
  people: Known[],
  presence: Presence,
): Talk {
  const all = members(g, people, presence);
  const named = (device: string) =>
    !device
      ? "You"
      : (all.find((m) => m.devices.includes(device))?.name ??
        // Somebody who is no longer on the list.
        people.find((p) => p.devices.some((d) => d.key === device))?.name ??
        "Somebody who left");
  /** How it stands with each person: as well as with their best device. */
  const by = (to: Delivery[]) => {
    const each = new Map<string, Delivery[]>();
    for (const d of to) {
      const name = named(d.device);
      if (name !== "You") each.set(name, [...(each.get(name) ?? []), d]);
    }
    const got: string[] = [];
    const not = new Map<Delivery["state"] | Delivery["why"], string[]>();
    let expires = Infinity;
    for (const [name, all] of each) {
      if (all.some((d) => ["delivered", "read", "noted"].includes(d.state))) {
        got.push(name);
        continue;
      }
      const d =
        all.find((d) => d.state === "waiting" && d.why !== "away") ??
        all.find((d) => d.state === "waiting") ??
        all[0];
      // Nothing is meant for somebody who is no longer in it.
      if (d.state === "out") continue;
      const why = d.state === "waiting" ? d.why : d.state;
      if (d.state === "waiting") expires = Math.min(expires, d.expires);
      not.set(why, [...(not.get(why) ?? []), name]);
    }
    return { got, not, expires };
  };
  return {
    id: g.key,
    name: g.name,
    there: all.some((m) => !m.me && !m.left && m.there),
    muted: g.muted,
    unread: g.unread,
    allowed: g.here && all.some((m) => !m.me && !m.left),
    typing: [...new Set(g.typing.map(named))].filter((n) => n !== "You"),
    group: g,
    named,
    others: "everyone else",
    stands: (to, now) => {
      const { got, not, expires } = by(to);
      if (!not.size) return { text: got.length ? "Delivered" : "Sent" };
      const some = got.length ? "Delivered to some. " : "";
      const [why, names] = [...not][0];
      const who = list(names);
      const text: Partial<Record<typeof why, string>> = {
        unable: `Not for ${who}, whose Bloop is too old for groups`,
        expired: `Not delivered to ${who}, who wasn’t there for 30 days`,
        refused: `${who} hasn’t let this group in yet`,
        off: `Waiting for ${who}, who has messages off`,
      };
      return {
        text:
          some +
          (text[why] ?? `Waiting for ${who}`) +
          (Number.isFinite(expires) ? ` · ${expiryText(expires, now)}` : ""),
      };
    },
    follows: (m) => {
      const who = list([...by(m.follows).not.values()].flat());
      if (!who) return "";
      return m.gone
        ? `Deleted here. Still to be seen by ${who} until their device hears of it.`
        : `The new words are not with ${who} yet.`;
    },
  };
}

/** Everybody and every group, whoever was heard of last first. */
export function talks(
  people: Person[],
  mail: Overview,
  presence: Presence,
  last: (id: string) => number,
): Talk[] {
  return [
    ...people.map((p) => withPerson(p, mail, presence)),
    ...(mail.groups ?? []).map((g) => inGroup(g, people, presence)),
  ].sort(
    (a, b) => Number(b.allowed) - Number(a.allowed) || last(b.id) - last(a.id),
  );
}

/** The `@name`s in a group that mean somebody, longest first. */
export const callable = (g: GroupView | undefined): string[] =>
  g
    ? [...g.people.filter((p) => !p.left).map((p) => p.name), "everyone"].sort(
        (a, b) => b.length - a.length,
      )
    : [];
/** What this person is called there by others. */
export const myName = (g: GroupView | undefined) =>
  g?.people.find((p) => p.me)?.name;

/** What was begun with `@` right before `at`, if anything. */
export function calling(text: string, at: number) {
  const m = /(^|\s)@([^\s@]{0,30}(?: [^\s@]{0,30})?)$/.exec(text.slice(0, at));
  return m && { from: at - m[2].length - 1, typed: m[2].toLowerCase() };
}
