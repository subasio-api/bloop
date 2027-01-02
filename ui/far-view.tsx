// The page of one computer in Bloop Reach, the same on a phone and on another
// computer: its lock, the conversation with it, and its windows.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Lock, LockOpen } from "lucide-react";
import {
  AWAY,
  OFF,
  sentence,
  type Far,
  type Numbers,
  type Window,
} from "./far";
import { RoomView } from "./room-view";
import { size } from "./room";

const long = (seconds: number) => {
  const [d, h, m] = [
    seconds / 86400,
    (seconds / 3600) % 24,
    (seconds / 60) % 60,
  ].map(Math.floor);
  return d ? `${d} d ${h} h` : h ? `${h} h ${m} min` : `${m} min`;
};
function Meter({
  name,
  share,
  children,
}: {
  name: string;
  share: number;
  children: ReactNode;
}) {
  return (
    <div className="rm-meter">
      <span>{name}</span>
      <strong>{children}</strong>
      <progress
        aria-label={name}
        max={1}
        value={Math.min(Math.max(share, 0), 1)}
      />
    </div>
  );
}
/** How it is doing, on one line, and all of it after a tap. */
export function Doing({ n }: { n: Numbers }) {
  const used = n.disk[1] - n.disk[0];
  return (
    <details className="rm-doing" aria-label="How it is doing">
      <summary>
        <span className="clip">
          Processor {Math.round(n.cpu)}% · Memory{" "}
          {Math.round((n.memory[0] / (n.memory[1] || 1)) * 100)}% ·{" "}
          {size(n.disk[0])} free
        </span>
      </summary>
      <Meter name="Processor" share={n.cpu / 100}>
        {Math.round(n.cpu)}% of {n.cores} cores
      </Meter>
      <Meter name="Memory" share={n.memory[0] / (n.memory[1] || 1)}>
        {size(n.memory[0])} of {size(n.memory[1])}
      </Meter>
      <Meter name="Disk" share={used / (n.disk[1] || 1)}>
        {size(n.disk[0])} free
      </Meter>
      <small>On for {long(n.up)}</small>
      <strong>Busiest programs</strong>
      <ul>
        {n.busy.map((p, i) => (
          <li key={i}>
            <span className="grow clip">{p.name}</span>
            <small>
              {Math.round(p.cpu)}% · {size(p.memory)}
            </small>
          </li>
        ))}
      </ul>
      {n.windows && (
        <small>With a window: {n.windows.join(", ") || "none"}</small>
      )}
    </details>
  );
}

function Windows({
  far,
  choose,
  back,
}: {
  far: Far;
  choose(w: Window): void;
  back(): void;
}) {
  const [all, setAll] = useState<Window[]>();
  const [problem, setProblem] = useState("");
  const look = () => {
    setProblem("");
    far.windows().then(setAll, (e) => setProblem((e as Error).message));
  };
  useEffect(look, []);
  return (
    <section className="rm rm-model" aria-label="Windows">
      <h2>Use a window</h2>
      <small>
        One at a time. Browsers, password managers and files with secrets are
        never shown.
      </small>
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {!all && !problem && <p role="status">Looking…</p>}
      {all?.length === 0 && (
        <p role="status">There is no window that may be shown.</p>
      )}
      {all?.map((w) => (
        <button className="rm-window" key={w.id} onClick={() => choose(w)}>
          <span className="grow clip">{w.title || w.app}</span>
          <small>{w.app}</small>
        </button>
      ))}
      <div className="rm-pair">
        <button onClick={back}>Back</button>
        <button onClick={look}>Look again</button>
      </div>
    </section>
  );
}

/** The lock, and what has to be done once before it opens. */
function Locked({
  far,
  here,
  proof,
}: {
  far: Far;
  here: string;
  proof: string;
}) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const act = (f: () => Promise<unknown>) => {
    setBusy(true);
    setProblem("");
    f()
      .catch((e) => setProblem((e as Error)?.message || "Try again."))
      .finally(() => setBusy(false));
  };
  const { name } = far.device;
  const { approves } = far.allowed!;
  const { never } = far.line;
  return (
    <section className="rm rm-model" aria-label="Locked">
      <h2>
        <Lock /> {name} is locked
      </h2>
      {approves === "waiting" ? (
        <p role="status">Now choose Allow on {name}.</p>
      ) : (
        <p>
          {approves === "no"
            ? `Set up ${proof} on this ${here} once. Then only you can open ${name} from it.`
            : `Unlock it with ${proof}. It locks again when you have not used it for 15 minutes.`}
        </p>
      )}
      {never && (
        <p className="bad" role="alert">
          {never}
        </p>
      )}
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {!never && approves !== "waiting" && (
        <button
          className="primary"
          disabled={busy}
          onClick={() =>
            act(() => (approves === "no" ? far.setUp() : far.unlock()))
          }
        >
          <LockOpen />
          {busy
            ? "One moment…"
            : approves === "no"
              ? "Set up"
              : `Unlock ${name}`}
        </button>
      )}
      {!never && problem && approves !== "no" && (
        <button
          className="plain"
          disabled={busy}
          onClick={() => act(() => far.setUp(true))}
        >
          Set it up again
        </button>
      )}
    </section>
  );
}

export function FarView({
  far,
  here,
  proof,
  see,
  whole,
}: {
  far: Far;
  /** What this device is: `phone` or `computer`. */
  here: "phone" | "computer";
  /** How the person shows that it is them. */
  proof: string;
  /** Opens one window. */
  see(w: Window): void;
  /** The way to all of its screen, where this device can show that. It is told whether
      the person there said yes to it. */
  whole?(allowed: boolean): ReactNode;
}) {
  const [choosing, setChoosing] = useState(false);
  const draft = useRef({ line: "" });
  const { allowed, room, numbers, way } = far;
  const { name } = far.device;
  if (!allowed)
    return (
      <p className="hint" role="status">
        {way === "asking"
          ? "Looking for it…"
          : way === "off"
            ? OFF
            : way === "not-yours"
              ? sentence("not-yours")
              : AWAY}
      </p>
    );
  if (!room)
    return (
      <p className="hint" role="status">
        Nothing is allowed yet. On {name}, open Bloop, go to Reach and choose
        Allow beside this {here}. If there is no such button, update Bloop
        there.
      </p>
    );
  if (room.state === "shut")
    return room.why === "locked" ? (
      <Locked far={far} here={here} proof={proof} />
    ) : (
      <p className="hint" role="status">
        {sentence(room.why)}
      </p>
    );
  if (choosing)
    return <Windows far={far} choose={see} back={() => setChoosing(false)} />;
  return (
    <>
      {allowed.screen !== undefined && whole?.(allowed.screen)}
      <RoomView
        room={room}
        name={name}
        draft={draft}
        windows={() => setChoosing(true)}
        status={numbers && <Doing n={numbers} />}
      />
    </>
  );
}
