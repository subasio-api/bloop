// Bloop Interact in the desktop window: the call there is, and the windows shown
// in it. It has no Tauri in it. While Interact is off, or nobody calls, the
// main window shows none of this.
import { useEffect, useState } from "react";
import {
  AppWindow,
  FileUp,
  Hand,
  Mic,
  MicOff,
  Pencil,
  Phone,
  PhoneOff,
} from "lucide-react";
import { whyEnded, type CallEnd, type Mode } from "./call-words";
import type { Glass, Mark } from "./glass";
import { GlassView } from "./glass-view";
import type { Person } from "./people-view";

export type Call = {
  peer: string;
  incoming: boolean;
  state: "calling" | "ringing" | "talking" | "ended";
  why: CallEnd | null;
  muted: boolean;
  they_muted: boolean;
  mic: boolean;
  weak: boolean;
  /** The program whose window they see. */
  shares: string | null;
  picture: Mode;
  /** They show a window. */
  watches: boolean;
};
/** What the snapshot says while Interact is on. */
export type Calls = { now: Call | null };
export type Shown = {
  id: number;
  app: string;
  title: string;
  private: boolean;
};

/** Whether this computer may call a device: another computer of somebody who
    may call here as well. Phones call; they are not called. */
export const callable = (
  people: Person[] | undefined,
  phones: Set<string>,
  id: string,
) =>
  !phones.has(id) &&
  !!people?.some(
    (p) =>
      p.effective.interact &&
      p.devices.some((d) => d.key === id && !d.replaces && d.kind !== "phone"),
  );

export function CallBar({
  call,
  name,
  answer,
  end,
  mute,
  show,
  unshare,
}: {
  call: Call;
  name: string;
  answer: () => unknown;
  /** Hangs up, declines, stops calling, or puts away one that is over. */
  end: () => unknown;
  mute: (on: boolean) => unknown;
  /** Missing where the list of windows is already open. */
  show?: () => unknown;
  unshare: () => unknown;
}) {
  const done = call.state === "ended" && call.why === "over";
  // One that ended as calls do needs no answer.
  useEffect(() => {
    if (!done) return;
    const t = setTimeout(end, 4000);
    return () => clearTimeout(t);
  }, [done]);
  const rings = call.incoming && call.state === "ringing";
  const talking = call.state === "talking";
  const words =
    call.state === "ended"
      ? whyEnded(call.why ?? "over", name, "computer")
      : talking
        ? `Talking with ${name}`
        : rings
          ? `${name} is calling`
          : call.state === "ringing"
            ? `Ringing at ${name}…`
            : `Calling ${name}…`;
  const more = !talking
    ? ""
    : call.weak
      ? "The connection is weak"
      : !call.mic
        ? "No microphone here. They can’t hear you, but you hear them"
        : call.they_muted
          ? `${name} is muted`
          : call.muted
            ? "You are muted"
            : "";
  return (
    <aside role={rings ? "alert" : "status"} className="call" aria-label="Call">
      <div>
        <strong>{words}</strong>
        {more && <small>{more}</small>}
        {talking && call.shares && (
          <small>
            {name} sees your {call.shares} window
          </small>
        )}
      </div>
      <span className="actions">
        {talking && (
          <button aria-pressed={call.muted} onClick={() => mute(!call.muted)}>
            {call.muted ? <MicOff /> : <Mic />}
            {call.muted ? "Unmute" : "Mute"}
          </button>
        )}
        {talking && call.shares ? (
          <button onClick={unshare}>
            <AppWindow /> Stop showing
          </button>
        ) : (
          talking &&
          show && (
            <button onClick={show}>
              <AppWindow /> Show a window
            </button>
          )
        )}
        {rings && (
          <button className="primary" onClick={answer}>
            <Phone /> Answer
          </button>
        )}
        {call.state === "ended" ? (
          <button onClick={end}>Dismiss</button>
        ) : (
          <button className="danger" onClick={end}>
            <PhoneOff /> {rings ? "Decline" : talking ? "Hang up" : "Cancel"}
          </button>
        )}
      </span>
    </aside>
  );
}

/** Which window to show. Private ones ask once more. */
export function WindowChoice({
  windows,
  name,
  choose,
  again,
}: {
  /** Missing while the system is asked. */
  windows: Shown[] | undefined;
  name: string;
  choose: (w: Shown) => unknown;
  again: () => unknown;
}) {
  const [asked, ask] = useState<Shown>();
  if (asked)
    return (
      <div className="windows">
        <p>
          <strong>Show {asked.app}?</strong> {name} will see everything in this
          window, also other pages you open in it.
        </p>
        <div className="actions">
          <button onClick={() => ask(undefined)}>Back</button>
          <button className="primary" onClick={() => choose(asked)}>
            Show it
          </button>
        </div>
      </div>
    );
  return (
    <div className="windows">
      <p>
        {name} sees only the window you choose. Password managers and files with
        secrets are never shown.
      </p>
      {!windows && <small role="status">Looking for windows…</small>}
      {windows?.length === 0 && (
        <small role="status">
          There is no window to show. Open one, then look again.
        </small>
      )}
      <ul>
        {windows?.map((w) => (
          <li key={w.id}>
            <button onClick={() => (w.private ? ask(w) : choose(w))}>
              <AppWindow />
              <span className="grow">
                <strong className="clip">{w.app}</strong>
                <small className="clip">
                  {w.private ? "Private unless you say so" : w.title}
                </small>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {windows && <button onClick={again}>Look again</button>}
    </div>
  );
}

/** Their window, or what they see of this computer's. Files dropped on it go
    to them as any others do. */
export function CallPicture({
  call,
  name,
  glass,
  over,
  drag,
  point,
  send,
}: {
  call: Call;
  name: string;
  glass: Glass;
  /** Files are held over it. */
  over: boolean;
  drag?: string;
  point: (m: Mark) => unknown;
  send: () => unknown;
}) {
  const [draws, draw] = useState(false);
  const own = !call.watches;
  return (
    <section
      className={over ? "shown over" : "shown"}
      data-peer={call.peer}
      aria-label={own ? "What they see" : "Their window"}
    >
      <div className="line">
        <h2 className="grow clip">
          {own
            ? `${name} sees this`
            : glass.title || glass.app || `${name} shows a window`}
        </h2>
        {!own && (
          <button aria-pressed={draws} onClick={() => draw(!draws)}>
            {draws ? <Hand /> : <Pencil />} {draws ? "Point" : "Draw"}
          </button>
        )}
        <button onClick={send}>
          <FileUp /> Send files
        </button>
      </div>
      <GlassView
        glass={glass}
        name={own ? "this computer" : name}
        voice
        own={own}
        draws={draws}
        point={own ? undefined : point}
      />
      <small>
        {drag
          ? `Drop to send to ${name}`
          : own
            ? `What ${name} points at appears here for a moment. Drop files here to send them.`
            : `Click to point at something for ${name}. Drop files here to send them.`}
      </small>
    </section>
  );
}
