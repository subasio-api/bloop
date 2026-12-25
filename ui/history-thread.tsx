// A history entry's reply thread with its inline Reply field, and the quick
// note form. Like request-cards.tsx these are plain functions of their props:
// the window keeps the drafts and talks to the core, so a test can mount them
// with a mocked command layer and no Tauri.
import type { Act } from "./request-cards";

/** One line of a thread, written here (`mine`) or by the other device. */
export type Reply = { at: number; mine: boolean; text: string };

export type ThreadJob = {
  at: number;
  peer: string;
  state: string;
  /** The transfer's manifest id, which a reply names. */
  transfer?: string;
  replies?: Reply[];
};

/** The longest reply or note, in characters. The core refuses longer. */
export const REPLY_MAX = 500;
/** The most replies one transfer keeps, from both sides together. */
export const REPLIES = 20;

const chars = (s: string) => [...s].length;

/** Only a transfer with another Bloop computer can be replied to. */
export const canReply = (j: ThreadJob) =>
  !!j.peer &&
  /^[0-9a-f]{64}$/.test(j.transfer ?? "") &&
  j.state !== "Note" &&
  (j.replies?.length ?? 0) < REPLIES;

export function Thread({
  job: j,
  who,
  draft,
  edit,
  sending,
  act,
}: {
  job: ThreadJob;
  who: string;
  draft: string;
  edit: (text: string) => void;
  /** A reply from this entry is on its way. */
  sending: boolean;
  act: Act;
}) {
  const replies = j.replies ?? [];
  const text = draft.trim();
  const long = chars(text) > REPLY_MAX;
  const ready = !!text && !long && !sending;
  const send = () => {
    if (ready) act("reply", JSON.stringify({ at: j.at, text }));
  };
  return (
    <div className="thread">
      {replies.length > 0 && (
        <ol aria-label={`Replies with ${who}`}>
          {replies.map((r, i) => (
            <li key={`${r.at}-${i}`} className={r.mine ? "mine" : undefined}>
              <small>{r.mine ? "You" : who}</small>
              <p className="message">{r.text}</p>
            </li>
          ))}
        </ol>
      )}
      {canReply(j) ? (
        <form
          className="reply"
          onSubmit={(e) => {
            e.preventDefault();
            send();
          }}
        >
          <input
            aria-label={`Reply to ${who}`}
            placeholder="Reply"
            value={draft}
            onChange={(e) => edit(e.currentTarget.value)}
          />
          <button type="submit" disabled={!ready}>
            {sending ? "Sending" : "Reply"}
          </button>
          {long && (
            <small className="caution">
              Keep it under {REPLY_MAX} characters.
            </small>
          )}
        </form>
      ) : (
        replies.length >= REPLIES && <small>This thread is full.</small>
      )}
    </div>
  );
}

/** The draft and sender behind an inline Reply on a request or held card. */
export type InlineReply = {
  draft: string;
  edit: (text: string) => void;
  /** A reply from this card is on its way. */
  sending: boolean;
  act: Act;
};

/**
 * A Reply field for a transfer that has no history entry yet: a request
 * waiting for an answer, or files held while away. The reply names the other
 * computer and the transfer; the core keeps it with the entry once it exists.
 */
export function ReplyBox({
  peer,
  transfer,
  who,
  reply: r,
}: {
  peer: string;
  transfer?: string;
  who: string;
  reply?: InlineReply;
}) {
  if (!r || !peer || !/^[0-9a-f]{64}$/.test(transfer ?? "")) return null;
  const text = r.draft.trim();
  const long = chars(text) > REPLY_MAX;
  const ready = !!text && !long && !r.sending;
  return (
    <form
      className="reply"
      onSubmit={(e) => {
        e.preventDefault();
        if (ready) r.act("reply", JSON.stringify({ peer, transfer, text }));
      }}
    >
      <input
        aria-label={`Reply to ${who} about this transfer`}
        placeholder="Reply"
        value={r.draft}
        onChange={(e) => r.edit(e.currentTarget.value)}
      />
      <button type="submit" disabled={!ready}>
        {r.sending ? "Sending" : "Reply"}
      </button>
      {long && (
        <small className="caution">Keep it under {REPLY_MAX} characters.</small>
      )}
    </form>
  );
}

/** A short note to a saved computer, about no transfer. */
export function QuickNote({
  devices,
  to,
  pick,
  draft,
  edit,
  sending,
  act,
}: {
  /** Saved computers: id and the name shown. */
  devices: { id: string; name: string }[];
  /** The chosen computer's id, or "" for none yet. */
  to: string;
  pick: (id: string) => void;
  draft: string;
  edit: (text: string) => void;
  sending: boolean;
  act: Act;
}) {
  if (!devices.length) return null;
  const text = draft.trim();
  const long = chars(text) > REPLY_MAX;
  const target = devices.some((d) => d.id === to) ? to : "";
  const ready = !!target && !!text && !long && !sending;
  return (
    <form
      className="reply quick-note"
      aria-label="Quick note"
      onSubmit={(e) => {
        e.preventDefault();
        if (ready) act("quick-note", JSON.stringify({ id: target, text }));
      }}
    >
      <select
        aria-label="Note to"
        value={target}
        onChange={(e) => pick(e.currentTarget.value)}
      >
        <option value="">Note to…</option>
        {devices.map((d) => (
          <option key={d.id} value={d.id}>
            {d.name}
          </option>
        ))}
      </select>
      <input
        aria-label="Quick note"
        placeholder="Quick note"
        value={draft}
        onChange={(e) => edit(e.currentTarget.value)}
      />
      <button type="submit" disabled={!ready}>
        {sending ? "Sending" : "Send note"}
      </button>
      {long && (
        <small className="caution">Keep it under {REPLY_MAX} characters.</small>
      )}
    </form>
  );
}
