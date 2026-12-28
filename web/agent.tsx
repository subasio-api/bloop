// An agent that works at the computer, as the phone shows it: what it does, what
// it waits for, and the way to take over. Everything it says is only text, and
// what is approved is built from the card and not from its words.
import { useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { clock } from "../ui/format";
import { spelled } from "./approve";
import type { Window } from "../ui/far";
import type { Agent, Asked, Pulse } from "./pulse";

type Act = (name: string, f: () => Promise<unknown>) => Promise<boolean>;
/** One thing at a time, and why it failed. */
export function useAct() {
  const [busy, setBusy] = useState("");
  const [problem, setProblem] = useState("");
  const act: Act = async (name, f) => {
    setBusy(name);
    setProblem("");
    try {
      await f();
      return true;
    } catch (e) {
      setProblem((e as Error)?.message || "That didn’t work. Try again.");
      return false;
    } finally {
      setBusy("");
    }
  };
  const trouble = problem && (
    <p className="bad" role="alert">
      {problem}
    </p>
  );
  return { busy, act, trouble };
}
const nameOf = (a: Agent) => a.name || "An agent";
const DOES: Record<Agent["state"], string> = {
  away: "Not here yet",
  working: "At work",
  waiting: "Waits for you",
  paused: "Stopped until you let it go on",
};
const DID: Record<string, (text: string) => string> = {
  windows: () => "Looked at the names of windows",
  read: (t) => `Read ${t || "a window"}`,
  picture: (t) => `Took a picture of ${t || "a window"}`,
  press: (t) => `Pressed ${t || "something"}`,
  write: (t) => `Typed into ${t || "a field"}`,
  run: (t) => `Ran ${t}`,
  no: () => "You said no",
  clicked: (t) => `Clicked ${t || "a field"} but did not type`,
  maybe: (t) => `Did only a part at ${t || "something"}, maybe`,
  asked: (t) => `You sent it a picture of ${t || "a window"}`,
};

type Part = { agent: Agent; pulse: Pulse; busy: string; act: Act };
/** What runs for it, each with a way to end it. */
function AgentRuns({ agent, pulse, busy, act }: Part) {
  return agent.runs?.map((r) => {
    const ends = r.state === "stopping" || agent.state === "paused";
    return (
      <div className="line" key={r.id}>
        <div className="grow">
          <code className="clip">{r.program}</code>
          <small>
            {ends ? "Stopping…" : `Running since ${clock(r.began)}`}
          </small>
        </div>
        <button
          aria-label={`Stop ${r.program}`}
          disabled={!!busy || ends}
          onClick={() => void act("stop", () => pulse.stop(r.id))}
        >
          Stop
        </button>
      </div>
    );
  });
}
export function AgentState(part: Part) {
  const { agent, pulse, busy, act } = part;
  const paused = agent.state === "paused";
  return (
    <>
      <div className="line">
        <div className="grow">
          <strong className="clip">{nameOf(agent)}</strong>
          <small role="status">
            {paused && agent.runs?.length
              ? "Stopping what it runs"
              : DOES[agent.state]}
          </small>
        </div>
        <button
          disabled={!!busy}
          onClick={() => void act("pause", () => pulse.pauseAgent(!paused))}
        >
          {paused ? "Let it go on" : "Take over"}
        </button>
      </div>
      <AgentRuns {...part} />
    </>
  );
}

function Words({ asked }: { asked: Asked }) {
  if (asked.kind === "odd")
    return (
      <p>
        This phone can’t show what it wants, so it can’t be approved. Update
        Bloop on both.
      </p>
    );
  const row = (what: string, ...words: string[]): ReactNode => (
    <>
      <dt>{what}</dt>
      {words.map((w, i) => (
        <dd key={i}>
          <code>{spelled(w)}</code>
        </dd>
      ))}
    </>
  );
  if (asked.kind === "run") {
    const { program, args, cwd } = asked.card;
    return (
      <>
        <dl>
          {row("Program", program)}
          {args.length > 0 && row("With", ...args)}
          {row("In", cwd)}
        </dl>
        <small>
          It runs once, as you, and can change or delete whatever you can.
          Approve only what you know.
        </small>
      </>
    );
  }
  const t = asked.card.touch;
  return (
    <>
      <dl>
        {t.act === "write" && row("Type", t.text)}
        {row(
          t.act === "write" ? `Into the ${t.role}` : `The ${t.role}`,
          t.name,
        )}
        {row("In the window", t.title)}
        {row("Of", t.app)}
      </dl>
      <small>
        It happens once. The window chose these names itself, so look at it if
        you are not sure.
      </small>
    </>
  );
}
/** What waits for the person, with yes and no. */
export function AgentCard({
  pulse,
  busy,
  act,
  see,
}: {
  pulse: Pulse;
  busy: string;
  act: Act;
  see?: ReactNode;
}) {
  const { asked } = pulse;
  if (!asked) return null;
  const left = Math.max(0, Math.ceil((asked.ends - Date.now()) / 1000));
  const good = asked.kind !== "odd" && left > 0;
  return (
    <div className="card asks" role="group" aria-label="Approve for the agent">
      <h2>
        {asked.kind === "touch"
          ? asked.card.touch.act === "write"
            ? "Let it type this?"
            : "Let it press this?"
          : "Let it run this?"}
      </h2>
      <Words asked={asked} />
      {good && (
        <small role="timer">
          Good for {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")}
        </small>
      )}
      {see}
      <div className="pair">
        <button
          disabled={!!busy}
          onClick={() => void act("decline", () => pulse.declineAgent(asked))}
        >
          Don’t allow
        </button>
        <button
          className="primary"
          disabled={!!busy || !good}
          onClick={() => void act("approve", () => pulse.approveAgent(asked))}
        >
          {busy === "approve" ? "Approving…" : "Approve"}
        </button>
      </div>
    </div>
  );
}

/** One line about the agent. A tap shows what it did. */
export function AgentPeek({
  pulse,
  agent,
  see,
}: {
  pulse: Pulse;
  agent: Agent;
  /** Opens a window, where that is allowed. */
  see: ((w: Window) => void) | undefined;
}) {
  const [open, setOpen] = useState(false);
  const { busy, act, trouble } = useAct();
  const { asked } = pulse;
  const window =
    asked?.kind === "touch"
      ? {
          id: asked.card.touch.window,
          app: asked.card.touch.app,
          title: asked.card.touch.title,
        }
      : agent.window;
  const look = see && window && (
    <button onClick={() => see(window)}>See that window</button>
  );
  return (
    <section className="panel" aria-label="The agent">
      {agent.state === "away" ? (
        <>
          <div>
            <strong>An agent may help</strong>
            <small>None is here yet. Start yours on {pulse.device.name}.</small>
          </div>
          <AgentRuns agent={agent} pulse={pulse} busy={busy} act={act} />
        </>
      ) : (
        <AgentState agent={agent} pulse={pulse} busy={busy} act={act} />
      )}
      <AgentCard
        pulse={pulse}
        busy={busy}
        act={act}
        see={asked?.kind === "touch" && look}
      />
      {trouble}
      {agent.state !== "away" && (
        <button
          className="ran peek"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          <span className="grow clip">{agent.says || "What it did"}</span>
          {open ? <ChevronDown /> : <ChevronRight />}
        </button>
      )}
      {open && agent.state !== "away" && (
        <>
          <ul className="plain" aria-label="What it did">
            {[...agent.steps].reverse().map((s, i) => (
              <li key={`${s.at}-${i}`}>
                <span className="grow">
                  {DID[s.what]?.(s.text) ?? "Did something else"}
                </span>
                <small>{clock(s.at)}</small>
              </li>
            ))}
            {!agent.steps.length && <li>Nothing yet</li>}
          </ul>
          {asked?.kind !== "touch" && look}
        </>
      )}
    </section>
  );
}
