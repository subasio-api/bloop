// Replies from the phone about a transfer: "Got it, thanks", "Missing slide
// 4". The engine sends each on its own connection (see `Engine::reply`), so a
// computer too old for replies refuses it and transfers are untouched. The
// computer keeps the thread in its history.
//
// The phone keeps what it replied for this visit only, like the note: reply
// text is never written to storage. Only the transfer's id is stored with a
// recent entry, so a reply can still be written after Bloop reopens.
//
// Replies and quick notes a computer sends arrive on the same kind of
// connection (see `take_note` in the phone engine). They are kept the same
// way: shown for this visit, never stored.
import { useEffect, useState, type FormEvent } from "react";
import { X } from "lucide-react";

/** The longest reply, in characters, as the engine and computers allow. */
export const REPLY = 500;
/** The most replies one transfer takes, as a computer keeps. */
export const REPLIES = 20;

/** A transfer id as the engine reports it: 64 lowercase hex characters. */
export const isTransfer = (re: unknown): re is string =>
  typeof re === "string" && /^[0-9a-f]{64}$/.test(re);

/** Why this text cannot go, or nothing when it can. Like the engine, it is
    trimmed and counted in characters, and never cut short. */
export function problem(text: string): string | undefined {
  const t = text.trim();
  if (!t) return "Write something first.";
  if ([...t].length > REPLY) return `Keep it under ${REPLY} characters.`;
  return undefined;
}

/** One line of a thread. `mine` is false only for what the computer wrote. */
export type Said = { at: number; text: string; mine?: boolean };
/** Replies from both sides during this visit, by computer and transfer. */
const threads = new Map<string, Said[]>();
const key = (device: string, re: string) => `${device}:${re}`;
export const said = (device: string, re: string) =>
  threads.get(key(device, re)) ?? [];
/** Screens showing a thread or the notes redraw when either changes. */
const watchers = new Set<() => void>();
export function watch(redraw: () => void) {
  watchers.add(redraw);
  return () => void watchers.delete(redraw);
}
const changed = () => watchers.forEach((w) => w());
/** Adds a reply to its thread, unless the thread is full. The cap counts
    both sides together, as a computer's does. */
export function remember(device: string, re: string, s: Said): Said[] {
  const list = said(device, re);
  if (list.length >= REPLIES) return list;
  const next = [...list, s];
  threads.set(key(device, re), next);
  changed();
  return next;
}

/** The most quick notes from one computer kept during a visit. */
export const QUICK_NOTES = 10;
/** A quick note a computer sent about no transfer. Shown for this visit only. */
export type QuickNote = { id: string; device: string; at: number; text: string };
let notes: QuickNote[] = [];
export const quickNotes = () => notes;
export function dismissNote(id: string) {
  notes = notes.filter((n) => n.id !== id);
  changed();
}

/** Lets go of every reply and note of a computer that was disconnected. */
export function forgetReplies(device: string) {
  for (const k of [...threads.keys()])
    if (k.startsWith(`${device}:`)) threads.delete(k);
  notes = notes.filter((n) => n.device !== device);
  changed();
}

/** What the engine asks about a note a saved computer sent (see `take_note`
    in the phone engine). It answers with whether the page kept it. */
export type Heard = {
  state: "Reply" | "Note";
  from?: string;
  transfer?: string;
  message?: string;
};
export const isHeard = (c: { state?: unknown }): boolean =>
  c.state === "Reply" || c.state === "Note";

/** Whether a note from a computer may be kept, and as what. Nothing a
    computer says is trusted: it must be saved here; a reply must be about a
    transfer this phone had with that very computer, and fit in its thread;
    quick notes are capped per computer; text is checked again. */
export function admit(
  n: Heard,
  saved: string[],
  knows: (device: string, re: string) => boolean,
): "reply" | "note" | undefined {
  const from = n.from;
  if (typeof from !== "string" || !saved.includes(from)) return undefined;
  if (typeof n.message !== "string" || problem(n.message)) return undefined;
  if (n.state === "Reply")
    return isTransfer(n.transfer) &&
      knows(from, n.transfer) &&
      said(from, n.transfer).length < REPLIES
      ? "reply"
      : undefined;
  if (n.state === "Note" && n.transfer === undefined)
    return notes.filter((x) => x.device === from).length < QUICK_NOTES
      ? "note"
      : undefined;
  return undefined;
}

let heardCount = 0;
/** Keeps a note the computer sent if `admit` allows it. Returns whether it
    was kept, which the engine passes back to the computer. */
export function hear(
  n: Heard,
  saved: string[],
  knows: (device: string, re: string) => boolean,
  now = Date.now(),
): boolean {
  const kind = admit(n, saved, knows);
  if (!kind) return false;
  const text = n.message!.trim();
  if (kind === "reply")
    remember(n.from!, n.transfer!, { at: now, text, mine: false });
  else {
    notes = [
      ...notes,
      { id: `note-${++heardCount}`, device: n.from!, at: now, text },
    ];
    changed();
  }
  return true;
}

/** The quick notes computers sent this visit, each with a Dismiss button. */
export function QuickNotes({ nameOf }: { nameOf(id: string): string }) {
  const [, redraw] = useState(0);
  useEffect(() => watch(() => redraw((x) => x + 1)), []);
  const list = quickNotes();
  if (!list.length) return null;
  return (
    <section className="notes" aria-label="Notes">
      {list.map((n) => (
        <div className="line" key={n.id} data-note={n.id}>
          <span className="grow">
            <small className="clip">From {nameOf(n.device)}</small>
            <span className="said">{n.text}</span>
          </span>
          <button
            className="icon"
            aria-label={`Dismiss note from ${nameOf(n.device)}`}
            onClick={() => dismissNote(n.id)}
          >
            <X />
          </button>
        </div>
      ))}
    </section>
  );
}

/** The reason shown when a reply did not go: the engine's own words, short. */
const reason = (e: unknown) =>
  ((e as Error)?.message || "Not delivered. Try again.").slice(0, 200);

/** A quick note to one saved computer, about no transfer. Like a reply, it
    is checked here, sent once, and never stored on this phone. */
export function NoteBox({
  to,
  send,
  onClose,
}: {
  to: string;
  /** Resolves once the computer kept the note. */
  send(text: string): Promise<void>;
  onClose(): void;
}) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [sent, setSent] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const why = problem(text);
    if (why) return setError(why);
    setBusy(true);
    setError("");
    setSent(false);
    try {
      await send(text.trim());
      setText("");
      setSent(true);
    } catch (err) {
      setError(reason(err));
    } finally {
      setBusy(false);
    }
  }
  return (
    <form className="line note-box" onSubmit={submit}>
      <input
        type="text"
        className="grow"
        autoFocus
        value={text}
        disabled={busy}
        aria-label={`Note to ${to}`}
        placeholder="A quick note, like “On my way”"
        onChange={(e) => {
          setText(e.target.value);
          if (error) setError("");
          if (sent) setSent(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") onClose();
        }}
      />
      <button type="submit" disabled={busy}>
        {busy ? "Sending…" : "Send note"}
      </button>
      <button type="button" className="icon" aria-label="Close note" onClick={onClose}>
        <X />
      </button>
      {sent && <small role="status">Sent.</small>}
      {error && (
        <small className="error" role="alert">
          {error}
        </small>
      )}
    </form>
  );
}

/** A Reply field and what this phone already replied about one transfer. */
export function ReplyBox({
  to,
  device,
  re,
  send,
}: {
  /** The computer's name, as the person named it. */
  to: string;
  device: string;
  re: string;
  /** Resolves once the computer kept the reply. */
  send(text: string): Promise<void>;
}) {
  const [list, setList] = useState(() => said(device, re));
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // A reply from the computer joins the thread while it is on screen.
  useEffect(() => {
    setList(said(device, re));
    return watch(() => setList(said(device, re)));
  }, [device, re]);
  const full = list.length >= REPLIES;
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const why = problem(text);
    if (why) return setError(why);
    const out = text.trim();
    setBusy(true);
    setError("");
    try {
      await send(out);
      setList(remember(device, re, { at: Date.now(), text: out }));
      setText("");
    } catch (err) {
      setError(reason(err));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="reply" data-reply={re}>
      {list.length > 0 && (
        <ul aria-label={`Replies with ${to}`}>
          {list.map((s, i) => (
            <li key={i} data-mine={s.mine !== false}>
              <small>{s.mine === false ? to : "You"}</small>{" "}
              <span className="said">{s.text}</span>
            </li>
          ))}
        </ul>
      )}
      {full ? (
        <small>This thread is full.</small>
      ) : (
        <form className="line" onSubmit={submit}>
          <input
            type="text"
            className="grow"
            value={text}
            disabled={busy}
            aria-label={`Reply to ${to}`}
            placeholder="Reply, like “Got it, thanks”"
            onChange={(e) => {
              setText(e.target.value);
              if (error) setError("");
            }}
          />
          <button type="submit" disabled={busy}>
            {busy ? "Sending…" : "Reply"}
          </button>
        </form>
      )}
      {error && (
        <small className="error" role="alert">
          {error}
        </small>
      )}
    </div>
  );
}
