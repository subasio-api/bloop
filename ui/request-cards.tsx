// The incoming request card and the "Ready to accept" held card. Both are plain
// functions of their props: the window keeps the ticks and talks to the core,
// so a test can mount them with a mocked command layer and no Tauri.
import type { Op } from "./ops";
import { ArrowDownToLine, Inbox } from "lucide-react";
import { ReplyBox, type InlineReply } from "./history-thread";
import { plural, size } from "./people-view";

/** A checked preview image the sender made: its type and base64 bytes. */
export type Thumb = { type: string; data: string };

/** Only types the core checked are drawn; anything else is left out. */
export const Preview = ({ t }: { t?: Thumb }) =>
  t && /^image\/(jpeg|png|webp)$/.test(t.type) ? (
    <img className="thumb" alt="" src={`data:${t.type};base64,${t.data}`} />
  ) : null;

export type RequestJob = {
  id: string;
  peer: string;
  count: number;
  total: number;
  programs: number;
  message: string;
  error: string;
  /** The transfer's manifest id, which a reply names. */
  transfer?: string;
  files?: [string, number][];
  /** Sender previews by position in `files`. */
  previews?: Record<string, Thumb>;
};

export type HeldView = {
  id: string;
  peer: string;
  message: string;
  /** The transfer's manifest id, which a reply names. */
  transfer?: string;
  total: number;
  count: number;
  /** `entry` is the file's position in the transfer, which saving takes. */
  files: { entry: number; name: string; size: number; thumb?: Thumb }[];
};

/** A command for the core: the same `op` and `value` the window sends. */
export type Act = (op: Op, value: string) => unknown;

/** Positions in `listed` that stay ticked, in order. Choosing needs every file in view. */
export const pickableRequest = (j: RequestJob) =>
  (j.files?.length ?? 0) > 1 && j.files!.length === j.count;

export function RequestCard({
  job: j,
  who,
  canBlock,
  off,
  toggle,
  act,
  reply,
}: {
  job: RequestJob;
  who: string;
  canBlock: boolean;
  /** Positions the user has unticked. Ignored unless the list can be chosen from. */
  off: number[];
  toggle: (position: number) => void;
  act: Act;
  /** Shows an inline Reply field when given. */
  reply?: InlineReply;
}) {
  const listed = j.files ?? [];
  const pickable = pickableRequest(j);
  const gone = pickable ? off : [];
  const taken = listed
    .map((f, k) => [f[1], k] as const)
    .filter(([, k]) => !gone.includes(k));
  const accept = () =>
    gone.length
      ? act(
          "accept-only",
          JSON.stringify({ id: j.id, only: taken.map(([, k]) => k) }),
        )
      : act("accept", j.id);
  return (
    <aside className="request">
      <ArrowDownToLine />
      <div className="grow">
        <strong>
          {who} wants to send you {plural(j.count, "file")}
        </strong>
        <small>
          <code>{size(j.total)}</code>
        </small>
        {j.message && <p className="message">{j.message}</p>}
        {j.programs > 0 && (
          <small className="caution">
            Contains {plural(j.programs, "program")}. Accept only if you
            expected it.
          </small>
        )}
        {j.error && <small className="caution">{j.error}</small>}
      </div>
      {canBlock && (
        <button className="plain" onClick={() => act("block", j.peer)}>
          Block
        </button>
      )}
      <button onClick={() => act("decline", j.id)}>Decline</button>
      <button className="primary" disabled={!taken.length} onClick={accept}>
        {gone.length ? "Accept chosen" : "Accept"}
      </button>
      {!!listed.length && (
        <ul aria-label="Files in this request">
          {listed.map(([name, bytes], k) => (
            <li key={name}>
              {pickable ? (
                <label>
                  <input
                    type="checkbox"
                    checked={!gone.includes(k)}
                    onChange={() => toggle(k)}
                  />
                  <Preview t={j.previews?.[k]} />
                  <span>{name}</span>
                </label>
              ) : (
                <span className="file">
                  <Preview t={j.previews?.[k]} />
                  <span>{name}</span>
                </span>
              )}
              <code>{size(bytes)}</code>
            </li>
          ))}
          {j.count > listed.length && <li>and {j.count - listed.length} more</li>}
        </ul>
      )}
      {pickable && gone.length > 0 && (
        <small className="chosen" role="status">
          {taken.length
            ? `${plural(taken.length, "file")} chosen, ${size(
                taken.reduce((a, [bytes]) => a + bytes, 0),
              )}. The others are never downloaded.`
            : "No files chosen. Tick at least one to accept."}
        </small>
      )}
      <ReplyBox peer={j.peer} transfer={j.transfer} who={who} reply={reply} />
    </aside>
  );
}

export function HeldCard({
  held: h,
  who,
  when,
  expires,
  off,
  toggle,
  act,
  reply,
}: {
  held: HeldView;
  who: string;
  /** Already formatted, such as "Today, 9:41". */
  when: string;
  /** Already formatted, such as "Expires in 6 days". Left out when unknown. */
  expires?: string;
  /** Entries the user has unticked. Ignored unless the list can be chosen from. */
  off: number[];
  toggle: (entry: number) => void;
  act: Act;
  /** Shows an inline Reply field when given. */
  reply?: InlineReply;
}) {
  const pickable = h.files.length > 1 && h.files.length === h.count;
  const gone = pickable ? off : [];
  const taken = h.files.filter((f) => !gone.includes(f.entry));
  const save = () =>
    act(
      "unpack-held",
      JSON.stringify({
        id: h.id,
        only: gone.length ? taken.map((f) => f.entry) : null,
      }),
    );
  return (
    <aside className="request held">
      <Inbox />
      <div className="grow">
        <strong>
          {who} left you {plural(h.count, "file")}
        </strong>
        <small>
          <code>{size(h.total)}</code> · Held {when}. Already here, so saving
          is instant.
          {expires ? ` ${expires}.` : ""}
        </small>
        {h.message && <p className="message">{h.message}</p>}
      </div>
      <button onClick={() => act("discard-held", h.id)}>Discard</button>
      <button className="primary" disabled={!taken.length} onClick={save}>
        {gone.length ? "Save chosen" : "Save"}
      </button>
      <ul aria-label="Files held for you">
        {h.files.map((f) => (
          <li key={f.entry}>
            {pickable ? (
              <label>
                <input
                  type="checkbox"
                  checked={!gone.includes(f.entry)}
                  onChange={() => toggle(f.entry)}
                />
                <Preview t={f.thumb} />
                <span>{f.name}</span>
              </label>
            ) : (
              <span className="file">
                <Preview t={f.thumb} />
                <span>{f.name}</span>
              </span>
            )}
            <code>{size(f.size)}</code>
          </li>
        ))}
        {h.count > h.files.length && (
          <li>and {h.count - h.files.length} more</li>
        )}
      </ul>
      {pickable && gone.length > 0 && (
        <small className="chosen" role="status">
          {taken.length
            ? `${plural(taken.length, "file")} chosen, ${size(
                taken.reduce((a, f) => a + f.size, 0),
              )}. The others are deleted unopened.`
            : "No files chosen. Tick at least one, or discard."}
        </small>
      )}
      <ReplyBox peer={h.peer} transfer={h.transfer} who={who} reply={reply} />
    </aside>
  );
}
