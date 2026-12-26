// Pure rules of the phone's send screen, kept free of the DOM and the engine so
// they can be checked without a paired computer.

export const over = (t: { state: string }) =>
  ["Complete", "Failed", "Declined", "Canceled"].includes(t.state);

/** A received transfer that ended without arriving leaves nothing behind: what
    part of it was stored is let go at once. The engine never resumes these. */
export const discarded = (c: { id: string; state: string }) =>
  c.id.startsWith("in-") &&
  ["Failed", "Canceled", "Declined", "Withdrawn"].includes(c.state);

export const size = (n: number) =>
  n < 1e6
    ? `${Math.max(1, Math.round(n / 1e3))} KB`
    : n < 1e9
      ? `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB`
      : `${(n / 1e9).toFixed(1)} GB`;

export const count = (n: number) => (n === 1 ? "1 file" : `${n} files`);

export const label = (names: string[]) =>
  names.length === 1 ? names[0] : `${names[0]} and ${names.length - 1} more`;

/** A send that ended without arriving can be repeated, if its computer is
    still saved. Received transfers and declined sends cannot. */
export const retryable = (
  t: { state: string; sending: boolean; again?: { to: { id: string } } },
  saved: string[],
) =>
  t.sending &&
  !!t.again &&
  (t.state === "Failed" || t.state === "Canceled") &&
  saved.includes(t.again.to.id);

/** What to do with each unfinished transfer of a computer being disconnected:
    an unanswered request is declined, anything moving is canceled. Finished
    ones are left alone. */
export function ending(
  list: {
    id: string;
    state: string;
    sending: boolean;
    from?: string;
    again?: { to: { id: string } };
  }[],
  device: string,
): { id: string; do: "decline" | "cancel" }[] {
  const out: { id: string; do: "decline" | "cancel" }[] = [];
  for (const t of list) {
    const mine = t.sending ? t.again?.to.id === device : t.from === device;
    if (!mine || over(t)) continue;
    out.push({ id: t.id, do: t.state === "Request" ? "decline" : "cancel" });
  }
  return out;
}

/** The four groups of four a person compares on both screens. Same rule as
    the computer's own `fingerprint`, so the two always read alike. */
export const safety = (id: string) =>
  id
    .slice(0, 16)
    .toUpperCase()
    .match(/.{1,4}/g)
    ?.join(" ") ?? "";

// ── Receiving ────────────────────────────────────────────────────────────

type Moving = {
  id: string;
  state: string;
  done?: number;
  speed?: number;
  sample?: [number, number];
};

/** Folds one change from the engine into the list shown on screen. A new
    transfer goes first; a request withdrawn by the computer disappears; the
    speed is measured over at least one second within the same state. `base`
    fills in what the engine does not say, and never overrides what is known. */
export function merge<T extends Moving>(
  all: T[],
  c: Moving & Partial<T>,
  now: number,
  base: Omit<T, "id" | "state">,
): T[] {
  const old = all.find((t) => t.id === c.id);
  if (c.state === "Withdrawn") return all.filter((t) => t !== old);
  const pace: Pick<Moving, "speed" | "sample"> = {};
  if (c.done !== undefined) {
    const [at, was] =
      old?.state === c.state && old.sample ? old.sample : [now, c.done];
    if (now - at > 1000) {
      pace.speed = ((c.done - was) / (now - at)) * 1000;
      pace.sample = [now, c.done];
    } else pace.sample = [at, was];
  }
  const next = { ...base, ...old, ...c, ...pace } as T;
  return old ? all.map((t) => (t === old ? next : t)) : [next, ...all];
}

/** The heading of an incoming request. */
export const asking = (who: string, files: { name: string }[] = []) =>
  `${who} wants to send ${files.length === 1 ? files[0].name : count(files.length)}`;

/** How long a transfer still needs, or nothing when it cannot be told. */
export function left(total: number, done: number, speed?: number) {
  const s = speed ? (total - done) / speed : 0;
  return s > 5400
    ? `about ${Math.round(s / 3600)} h left`
    : s > 90
      ? `about ${Math.round(s / 60)} min left`
      : s > 1
        ? `${Math.ceil(s)} s left`
        : "";
}

/** The one line under a transfer's title. */
export function status(t: {
  state: string;
  sending: boolean;
  device: string;
  error?: string;
  direct?: boolean;
  personal?: boolean;
  total?: number;
  done?: number;
  speed?: number;
}): string {
  const time = left(t.total ?? 0, t.done ?? 0, t.speed);
  // Only a shared public relay is slow; the owner's own relay is named.
  const via =
    t.direct === false &&
    (t.personal === true ? "personal relay" : "slow connection");
  const moving = (verb: string) =>
    [verb, via, time]
      .filter(Boolean)
      .join(" · ");
  const text: Record<string, string | undefined> = {
    Preparing: "Checking files",
    Connecting: `Connecting to ${t.device}`,
    Asking: `Waiting for ${t.device} to accept`,
    Sending: moving("Sending"),
    Receiving: moving("Receiving"),
    Waiting: t.error,
    Complete: t.sending ? `Sent to ${t.device}` : `From ${t.device}`,
    Declined: `${t.sending ? t.device : "You"} declined`,
    Canceled: t.error || "Canceled",
    Failed: t.error || "Did not work. Try again.",
  };
  return text[t.state] ?? "";
}

/** A received transfer whose files are waiting on the phone to be saved. */
export const waiting = (t: { state: string; sending: boolean }) =>
  t.state === "Complete" && !t.sending;

/** Removing a received transfer nobody saved deletes its files, so ask first. */
export const confirmRemove = (
  t: { state: string; sending: boolean },
  saved: boolean,
) => over(t) && waiting(t) && !saved;

/** Saves received files: the share sheet where the browser can share them,
    so photos can go to Photos; otherwise one download each. Closing the
    share sheet is not an error. Other failures are passed on. */
export async function deliver<F>(
  list: F[],
  share: ((files: F[]) => Promise<void>) | undefined,
  download: (file: F) => void,
): Promise<"shared" | "downloaded" | "closed" | "gone"> {
  if (!list.length) return "gone";
  if (share) {
    try {
      await share(list);
      return "shared";
    } catch (e) {
      if ((e as { name?: string })?.name === "AbortError") return "closed";
      throw e;
    }
  }
  for (const file of list) download(file);
  return "downloaded";
}

/** Splits chosen files into those worth sending and empty ones. A file with
    nothing in it (often a photo still in iCloud, or a cut-off copy) would
    arrive as an empty file, so it is left out and named to the person. */
export function admit<F extends { name: string; size: number }>(
  chosen: F[],
): { files: F[]; notice: string } {
  const files = chosen.filter((f) => f.size > 0);
  const empty = chosen.filter((f) => f.size === 0).map((f) => f.name);
  const notice = !empty.length
    ? ""
    : empty.length === 1
      ? `${empty[0]} is empty, so it was left out.`
      : `${empty.length} empty files were left out.`;
  return { files, notice };
}

/** True when the browser can actually read the start of the file. Files that
    were deleted, moved, or are still downloading from iCloud fail here. */
export async function readable(f: {
  slice: (a: number, b: number) => { arrayBuffer: () => Promise<unknown> };
}): Promise<boolean> {
  try {
    await f.slice(0, 1).arrayBuffer();
    return true;
  } catch {
    return false;
  }
}

/** Like `admit`, and also leaves out files that cannot be read, naming them.
    The other files in the same pick stay sendable. */
export async function admitReadable<
  F extends {
    name: string;
    size: number;
    slice: (a: number, b: number) => { arrayBuffer: () => Promise<unknown> };
  },
>(chosen: F[]): Promise<{ files: F[]; notice: string }> {
  const got = admit(chosen);
  const ok = await Promise.all(got.files.map((f) => readable(f)));
  const files = got.files.filter((_, i) => ok[i]);
  const bad = got.files.filter((_, i) => !ok[i]).map((f) => f.name);
  const unread = !bad.length
    ? ""
    : bad.length === 1
      ? `${bad[0]} could not be read, so it was left out.`
      : `${bad.length} files could not be read and were left out.`;
  return { files, notice: [got.notice, unread].filter(Boolean).join(" ") };
}

/** A pasted pairing code as one line. Line breaks, tabs and runs of spaces
    become single spaces, invisible zero-width characters are dropped, and the
    ends are trimmed. Words are never joined or changed, so the engine still
    does all the reading of the code. */
export const tidy = (text: string) =>
  text
    .replace(/[\u200b-\u200d\u2060\ufeff]/g, "")
    .replace(/\s+/g, " ")
    .trim();

/** Tapping a computer sends what is ready, or first asks which files. */
export const tap = (staged: number): "send" | "pick" =>
  staged > 0 ? "send" : "pick";

/** Files back from the picker. If a computer was tapped first they go to it
    straight away; otherwise they join the list. Choosing nothing changes
    nothing. A computer removed meanwhile is not sent to. */
export function picked<F, D extends { id: string }>(
  staged: F[],
  chosen: F[],
  tapped: D | undefined,
  saved: string[],
): { staged: F[]; send?: { to: D; files: F[] } } {
  if (!chosen.length) return { staged };
  const all = [...staged, ...chosen];
  if (tapped && saved.includes(tapped.id))
    return { staged: [], send: { to: tapped, files: all } };
  return { staged: all };
}
