// Pure decisions behind Bloop Message: who can be written to, what is said
// about a message, and which transfer a message's files belong to. The core
// decides what happens; this only puts it in words, so a test needs no window.
import type { Person } from "./people-view";
import { expiryText } from "./people-rules";
import type { Held, Job } from "./types";
import type { Voice } from "./voice-player";

/** How a message of mine stands with one device. The core's `State`. */
export type Delivery = {
  device: string;
  state:
    | "waiting"
    | "delivered"
    | "expired"
    | "noting"
    | "unsure"
    | "noted"
    | "read";
  why: "away" | "refused" | "too-long" | "too-old" | "off";
  expires: number;
};
export type MessageFiles = {
  /** The transfer's id, as jobs, held files and history name it. */
  transfer: string;
  to: string;
  /** They were sent to this very computer. */
  here: boolean;
  name: string;
  count: number;
  total: number;
  preview: { type: string; data: string } | null;
};
export type Message = {
  seq: number;
  id: string;
  mine: boolean;
  author: string;
  /** Whether this version can show it. */
  known: boolean;
  text: string;
  at: number;
  quote: { mine: boolean; text: string } | null;
  to: Delivery[];
  files: MessageFiles | null;
  /** Something spoken, as far as it is here. Its id is the message's. */
  voice?: Voice | null;
};
/** What a message is called where it is only mentioned. */
export const mention = (m: Pick<Message, "text" | "files" | "voice">) =>
  m.text || m.files?.name || (m.voice ? "Voice note" : "");
/** What the snapshot says while messages are on. */
export type Overview = {
  changes: number;
  unread: Record<string, number>;
  typing: string[];
  holds: boolean;
  /** Phones that asked for it are told that something waits. */
  rings?: boolean;
};

/** The core's limits, in characters. It refuses longer ones as well. */
export const TEXT_MAX = 4000;
export const CAPTION_MAX = 1000;
export const chars = (s: string) => [...s].length;

/** The person behind a device, if messages may go there. */
export const personToMessage = (
  people: Person[] | undefined,
  device: string,
): Person | undefined =>
  people?.find(
    (p) =>
      p.effective.message &&
      p.devices.some((d) => d.key === device && !d.replaces),
  );

export type Standing = {
  text: string;
  /** It did not arrive, or nobody knows. The one thing to do is write it again. */
  again?: boolean;
};

/** One line on where a message of mine is. A person with several devices has
 *  it once one of them does. Never says more than the core knows. */
export function standing(to: Delivery[], who: string, now: number): Standing {
  const at = (...states: Delivery["state"][]) =>
    to.find((d) => states.includes(d.state));
  if (at("read")) return { text: "Read" };
  if (at("delivered")) return { text: "Delivered" };
  if (at("noted")) return { text: "Delivered as a note" };
  if (at("unsure"))
    return {
      text: `Sent as a note, but ${who}’s device didn’t confirm it.`,
      again: true,
    };
  const d =
    to.find((d) => d.state === "waiting" && d.why !== "away") ??
    at("waiting", "noting");
  if (!d)
    return {
      text: `Not delivered. ${who} wasn’t there for 30 days.`,
      again: true,
    };
  const why = {
    away: `Waiting for ${who}`,
    refused: `Waiting. ${who} hasn’t allowed messages from you`,
    "too-long": `Waiting. Too long for a note, and ${who} has messages off`,
    "too-old": `Waiting. ${who} needs to update Bloop`,
    off: `Waiting. ${who} has messages off`,
  }[d.why];
  return { text: `${why} · ${expiryText(d.expires, now)}` };
}

export type Linked =
  | { is: "request" | "moving"; job: Job }
  | { is: "held"; held: Held }
  | { is: "over"; job: Job }
  | { is: "elsewhere" }
  | { is: "unknown" };

/** The transfer a message's files travel in, as it stands on this computer. */
export function linked(
  m: Message,
  f: MessageFiles,
  jobs: Job[],
  held: Held[],
  history: Job[],
): Linked {
  const peer = m.mine ? f.to : m.author;
  const same = (j: Job) =>
    j.transfer === f.transfer && j.peer === peer && j.sending === m.mine;
  const over = ["Complete", "Held", "Canceled", "Failed", "Declined"];
  const job = jobs.find((j) => same(j) && !over.includes(j.state));
  if (job) return { is: job.state === "Request" ? "request" : "moving", job };
  if (!m.mine && !f.here) return { is: "elsewhere" };
  const kept =
    !m.mine && held.find((h) => h.transfer === f.transfer && h.peer === peer);
  if (kept) return { is: "held", held: kept };
  // The newest one: the same files may have been sent before.
  // Ended jobs count as well, for someone who keeps no history.
  const past = [...jobs, ...history]
    .filter(same)
    .reduce<Job | undefined>((a, b) => (a && a.at > b.at ? a : b), undefined);
  return past ? { is: "over", job: past } : { is: "unknown" };
}

/** One line on files that are on their way. */
export function movingText(j: Job, who: string): string {
  switch (j.state) {
    case "Transferring":
      return j.done >= j.total
        ? "Checking the files…"
        : j.stalled
          ? `Waiting for ${who}’s device`
          : j.sending
            ? "Sending"
            : "Receiving";
    case "Paused":
      return "Paused";
    case "Awaiting acceptance":
      return `Waiting for ${who} to accept`;
    case "Holding":
      return j.sending ? `Being kept for ${who}` : "Being kept for you";
    default:
      return j.sending
        ? `Waiting for ${who}. Keep the original in place.`
        : `Waiting for ${who}’s device`;
  }
}
/** The core's own sentence on a failure, unless it speaks of parts nobody but
 *  its authors knows. */
export const overDetail = (j: Job): string | undefined =>
  /\b(peer|ticket|relay|manifest|endpoint|node|stream)\b/i.test(j.error)
    ? undefined
    : j.error || undefined;
/** One line on files that are no longer on their way. */
export function overText(j: Job, who: string): string {
  switch (j.state) {
    case "Complete":
      return !j.sending
        ? "Saved"
        : j.held
          ? `Kept for ${who} to review`
          : `${who} has it`;
    case "Declined":
      return j.sending ? `${who} declined` : "You declined";
    case "Canceled":
      return j.error ? `${who} canceled` : "Canceled";
    case "Held":
      return "No longer kept here";
    default:
      return j.failed > 0 && j.failed < j.count
        ? "Some files didn’t arrive."
        : j.sending
          ? `${who} didn’t get it.`
          : "It didn’t arrive.";
  }
}
/** What is said when no transfer of a message's files is known here. */
export const unknownText = (to: Delivery[], who: string, now: number) =>
  to.some((d) => ["delivered", "read", "noted"].includes(d.state))
    ? "The message arrived. How the files went is no longer known here."
    : standing(to, who, now).text;
