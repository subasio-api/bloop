// The page for one computer in Bloop Reach, over the main one, with a way back.
// Nothing of it exists while Reach is off.
import { useEffect, useRef, useState } from "react";
import { ChevronLeft } from "lucide-react";
import type { Window } from "../ui/far";
import { FarView } from "../ui/far-view";
import { spelled } from "./approve";
import { AgentPeek } from "./agent";
import type { Device } from "./bloop";
import { Pulse, readable, type Asker, type Run } from "./pulse";
import { WindowPlace } from "./windows";

const PROOF = "your face, fingerprint or passcode";
const short = (path: string) => path.split(/[\\/]/).pop() || path;
const state = (r: Run) =>
  r.state === "running"
    ? "Running"
    : r.state === "stopped"
      ? "Stopped"
      : r.state === "failed"
        ? "Could not start"
        : r.code === 0
          ? "Done"
          : r.code === null
            ? "Ended"
            : `Ended with ${r.code}`;
export function PulseView({
  engine,
  device,
  back,
}: {
  engine: () => Asker;
  device: Device;
  back(): void;
}) {
  const [, redraw] = useState(0);
  const [pulse, setPulse] = useState<Pulse>();
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState("");
  const [seen, setSeen] = useState<Window>();
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const p = new Pulse(engine, device, () => redraw((n) => n + 1));
    setPulse(p);
    title.current?.focus();
    return () => p.end();
  }, [device.id]);
  // The time a card has left runs also while nothing else changes.
  const asked = pulse?.asked;
  useEffect(() => {
    if (!asked) return;
    const t = setInterval(() => redraw((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [asked]);
  async function act(name: string, f: () => Promise<unknown>) {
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
  }
  const head = (
    <div className="line">
      <button className="icon" aria-label="Back" onClick={back}>
        <ChevronLeft />
      </button>
      <h1 className="grow clip" ref={title} tabIndex={-1}>
        {device.name}
      </h1>
    </div>
  );
  const trouble = problem && (
    <p className="bad" role="alert">
      {problem}
    </p>
  );
  if (!pulse) return <main className="pulse">{head}</main>;

  const { allowed, open } = pulse;
  // Without the computer nobody knows whether it still runs, so that is said.
  if (open && allowed) {
    const { run } = open;
    return (
      <main className="pulse">
        <div className="line">
          <button
            className="icon"
            aria-label="Back to the computer"
            onClick={() => pulse.shut()}
          >
            <ChevronLeft />
          </button>
          <h1 className="grow clip">{short(run.words[0])}</h1>
          <small role="status">
            {open.over && run.state === "running" ? "Unknown" : state(run)}
          </small>
        </div>
        <code className="asked">{run.words.map(spelled).join(" ")}</code>
        {trouble}
        {open.cut && (
          <small>
            {open.cut === "start"
              ? "The beginning is no longer kept."
              : "Some of it is no longer kept."}
          </small>
        )}
        <pre className="output" tabIndex={0} aria-label="What it wrote">
          {readable(open.text) ||
            (run.state === "running" ? "Nothing yet" : "It wrote nothing")}
        </pre>
        {open.over && !open.whole && <small>{open.over}</small>}
        {run.state === "running" && !open.over && (
          <button
            className="big"
            disabled={!!busy}
            onClick={() => void act("stop", () => pulse.stop(run.id))}
          >
            Stop it
          </button>
        )}
      </main>
    );
  }

  if (seen)
    return (
      <WindowPlace
        pulse={pulse}
        window={seen}
        back={() => setSeen(undefined)}
      />
    );
  // What only the agent needs: it asks for a yes under a lease of its own.
  const run = pulse.lease("run");
  const sees =
    pulse.lease("glass") || pulse.room?.state === "open" ? setSeen : undefined;
  return (
    <main className="pulse">
      {head}
      {allowed?.agent && (
        <AgentPeek pulse={pulse} agent={allowed.agent} see={sees} />
      )}
      {run && allowed?.approves === "no" && !pulse.lease("all") && (
        <section className="panel" aria-label="Approving">
          <small>
            An agent on {device.name} needs your yes for what it does. Set that
            up once.
          </small>
          {pulse.line.never ? (
            <p className="bad" role="alert">
              {pulse.line.never}
            </p>
          ) : (
            <button
              className="primary big"
              disabled={!!busy}
              onClick={() => void act("setup", () => pulse.setUp())}
            >
              Set up approving
            </button>
          )}
        </section>
      )}
      {trouble}
      {(!run || pulse.lease("all")) && (
        <FarView far={pulse} here="phone" proof={PROOF} see={setSeen} />
      )}
      {allowed && allowed.runs.length > 0 && (
        <section aria-label="Commands so far">
          {[...allowed.runs].reverse().map((r) => (
            <button key={r.id} className="ran" onClick={() => pulse.follow(r)}>
              <span className="grow clip">
                {[short(r.words[0]), ...r.words.slice(1)].join(" ")}
              </span>
              <small>{state(r)}</small>
            </button>
          ))}
        </section>
      )}
    </main>
  );
}
