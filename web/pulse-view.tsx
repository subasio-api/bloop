// The page for one computer in Bloop Reach, and the switch for all of it. A
// page of its own over the main one, with a way back. Nothing of it exists while
// Reach is off.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronLeft } from "lucide-react";
import { clock } from "../ui/format";
import { INSECURE, spelled, wayOf } from "./approve";
import { AgentPeek } from "./agent";
import type { Bloop, Device } from "./bloop";
import { size } from "./flow";
import {
  AWAY,
  looksLikeShell,
  OFF,
  Pulse,
  readable,
  sentence,
  wordsOf,
  type Asker,
  type Notice,
  type Numbers,
  type Run,
  type Window,
} from "./pulse";
import { WindowPage } from "./windows";

const long = (seconds: number) => {
  const [d, h, m] = [
    seconds / 86400,
    (seconds / 3600) % 24,
    (seconds / 60) % 60,
  ].map(Math.floor);
  return d ? `${d} d ${h} h` : h ? `${h} h ${m} min` : `${m} min`;
};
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
const told = (n: Notice, runs: Run[]) => {
  const run = runs.find((r) => r.id === n.run);
  const what = run ? short(run.words[0]) : "A command";
  return n.what === "line"
    ? `${what} wrote: ${n.text}`
    : n.what === "quiet"
      ? `${what} wrote nothing for ${n.text} seconds`
      : n.what === "file"
        ? `${short(n.text)} changed`
        : n.text === "0"
          ? `${what} is done`
          : `${what} ended${/^-?\d+$/.test(n.text) ? ` with ${n.text}` : ""}`;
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
    <div className="meter">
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
function Doing({ n }: { n: Numbers }) {
  const used = n.disk[1] - n.disk[0];
  return (
    <section className="panel" aria-label="How it is doing">
      <Meter name="Processor" share={n.cpu / 100}>
        {Math.round(n.cpu)}%
      </Meter>
      <Meter name="Memory" share={n.memory[0] / (n.memory[1] || 1)}>
        {size(n.memory[0])} of {size(n.memory[1])}
      </Meter>
      <Meter name="Disk" share={used / (n.disk[1] || 1)}>
        {size(n.disk[0])} free
      </Meter>
      <small>On for {long(n.up)}</small>
      <details>
        <summary>Busiest programs</summary>
        <ul className="plain">
          {n.busy.map((p, i) => (
            <li key={i}>
              <span className="grow clip">{p.name}</span>
              <small>
                {Math.round(p.cpu)}% · {size(p.memory)}
              </small>
            </li>
          ))}
        </ul>
      </details>
      {n.windows && (
        <details>
          <summary>Programs with a window</summary>
          <ul className="plain">
            {n.windows.map((name) => (
              <li key={name}>{name}</li>
            ))}
            {!n.windows.length && <li>None</li>}
          </ul>
        </details>
      )}
    </section>
  );
}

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
  const [line, setLine] = useState("");
  const [ending, setEnding] = useState(true);
  const [pattern, setPattern] = useState("");
  const [quiet, setQuiet] = useState(0);
  const [file, setFile] = useState("");
  const [watched, setWatched] = useState<string[]>([]);
  const [windows, setWindows] = useState<Window[]>();
  const [seen, setSeen] = useState<Window>();
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const p = new Pulse(engine, device, () => redraw((n) => n + 1));
    setPulse(p);
    title.current?.focus();
    return () => p.end();
  }, [device.id]);
  // The time a card has left runs also while nothing else changes.
  const waiting = pulse?.waiting ?? pulse?.asked;
  useEffect(() => {
    if (!waiting) return;
    const t = setInterval(() => redraw((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [waiting]);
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

  const { allowed, numbers, open, way } = pulse;
  if (!allowed)
    return (
      <main className="pulse">
        {head}
        <p className="hint" role="status">
          {way === "asking"
            ? "Looking for it…"
            : way === "off"
              ? OFF
              : way === "not-yours"
                ? sentence("not-yours")
                : AWAY}
        </p>
      </main>
    );

  if (pulse.waiting) {
    const left = Math.max(
      0,
      Math.ceil((pulse.waiting.ends - Date.now()) / 1000),
    );
    const { card } = pulse.waiting;
    return (
      <main className="pulse">
        {head}
        <section
          className="panel card"
          role="group"
          aria-label="Approve this command"
        >
          <h2>Run this on {device.name}?</h2>
          <dl>
            <dt>Program</dt>
            <dd>
              <code>{spelled(card.program)}</code>
            </dd>
            {card.args.length > 0 && <dt>With</dt>}
            {card.args.map((a, i) => (
              <dd key={i}>
                <code>{spelled(a)}</code>
              </dd>
            ))}
            <dt>In</dt>
            <dd>
              <code>{spelled(card.cwd)}</code>
            </dd>
          </dl>
          <small>
            It runs once, as you, and can change or delete whatever you can.
            Approve only what you know.
          </small>
          {trouble}
          {left > 0 ? (
            <small role="timer">
              Good for {Math.floor(left / 60)}:
              {String(left % 60).padStart(2, "0")}
            </small>
          ) : (
            <p className="bad" role="alert">
              {sentence("card-expired")}
            </p>
          )}
          <div className="pair">
            <button
              disabled={!!busy}
              onClick={() => void act("decline", () => pulse.decline())}
            >
              Don’t run
            </button>
            <button
              className="primary"
              disabled={!!busy || !left}
              onClick={() => void act("approve", () => pulse.approve())}
            >
              {busy === "approve" ? "Approving…" : "Approve"}
            </button>
          </div>
        </section>
      </main>
    );
  }

  if (open) {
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

  const glass = pulse.lease("glass");
  if (seen)
    return (
      <WindowPage
        pulse={pulse}
        window={seen}
        back={() => setSeen(undefined)}
      />
    );
  const run = pulse.lease("run");
  const look = pulse.lease("look");
  const words = wordsOf(line);
  const ready = allowed.approves === "yes";
  return (
    <main className="pulse">
      {head}
      {!look && !run && !glass && (
        <p className="hint" role="status">
          Nothing is allowed yet. On {device.name}, open Bloop and choose Reach
          beside this phone.
        </p>
      )}
      {allowed.agent && (
        <AgentPeek
          pulse={pulse}
          agent={allowed.agent}
          see={glass && setSeen}
        />
      )}
      {look && !numbers && <p className="hint">Looking…</p>}
      {numbers && <Doing n={numbers} />}
      {glass && (
        <section className="panel" aria-label="Windows">
          <h2>Use a window</h2>
          <small>
            One at a time. Browsers, password managers and files with secrets
            are never shown.
          </small>
          {windows?.length === 0 && (
            <p role="status">There is no window that may be shown.</p>
          )}
          {windows && windows.length > 0 && (
            <ul className="chosen">
              {windows.map((w) => (
                <li key={w.id}>
                  <button className="ran" onClick={() => setSeen(w)}>
                    <span className="grow clip">{w.title || w.app}</span>
                    <small>{w.app}</small>
                  </button>
                </li>
              ))}
            </ul>
          )}
          <button
            className={windows ? "" : "primary big"}
            disabled={!!busy}
            onClick={() =>
              void act("windows", async () => setWindows(await pulse.windows()))
            }
          >
            {busy === "windows"
              ? "Looking…"
              : windows
                ? "Look again"
                : "Show its windows"}
          </button>
        </section>
      )}
      {run && (
        <section className="panel" aria-label="Commands">
          <h2>Run a command</h2>
          {allowed.approves === "waiting" && (
            <p role="status">Now choose Allow on {device.name}.</p>
          )}
          {allowed.approves === "no" &&
            (wayOf(location) ? (
              <>
                <small>
                  Each command waits for your yes on this phone. Set that up
                  once.
                </small>
                <button
                  className="primary big"
                  disabled={!!busy}
                  onClick={() => void act("setup", () => pulse.setUp())}
                >
                  Set up approving
                </button>
              </>
            ) : (
              <p className="bad" role="alert">
                {INSECURE}
              </p>
            ))}
          {ready && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (!words?.length || busy) return;
                const rules = {
                  end: ending,
                  ...(pattern.trim() && { line: pattern.trim() }),
                  ...(quiet && { quiet }),
                };
                void act("review", () => pulse.review(words, rules)).then(
                  (ok) => ok && setLine(""),
                );
              }}
            >
              <input
                type="text"
                aria-label="Command"
                placeholder="git status"
                autoCapitalize="none"
                autoCorrect="off"
                autoComplete="off"
                spellCheck={false}
                maxLength={4000}
                value={line}
                onChange={(e) => {
                  // Phones like to make quotes and dashes pretty.
                  setLine(
                    e.target.value
                      .replace(/[“”]/g, '"')
                      .replace(/[‘’]/g, "'")
                      .replace(/—/g, "--"),
                  );
                  setProblem("");
                }}
              />
              <small className="clip">In {run.folders[0]}</small>
              {line && !words && (
                <small role="status">A quote is still open.</small>
              )}
              {words && looksLikeShell(words) && (
                <small role="status">
                  Signs such as | or * have no meaning here. The program gets
                  them as they are.
                </small>
              )}
              <details>
                <summary>Tell me when</summary>
                <label className="switch">
                  <span className="grow">It ends</span>
                  <input
                    type="checkbox"
                    checked={ending}
                    onChange={(e) => setEnding(e.target.checked)}
                  />
                </label>
                <label className="field">
                  A line has
                  <input
                    type="text"
                    placeholder="error|warning"
                    autoCapitalize="none"
                    autoCorrect="off"
                    spellCheck={false}
                    maxLength={200}
                    value={pattern}
                    onChange={(e) => setPattern(e.target.value)}
                  />
                </label>
                <label className="field">
                  It writes nothing for
                  <select
                    value={quiet}
                    onChange={(e) => setQuiet(Number(e.target.value))}
                  >
                    <option value={0}>Don’t tell me</option>
                    <option value={30}>30 seconds</option>
                    <option value={120}>2 minutes</option>
                    <option value={600}>10 minutes</option>
                  </select>
                </label>
              </details>
              <button
                className="primary big"
                disabled={!words?.length || !!busy}
              >
                {busy === "review" ? "Asking…" : "Review"}
              </button>
            </form>
          )}
          {trouble}
        </section>
      )}
      {!run && trouble}
      {allowed.runs.length > 0 && (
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
      {allowed.notices.length > 0 && (
        <section aria-label="What happened" aria-live="polite">
          <h2>What happened</h2>
          <ul className="plain">
            {allowed.notices
              .slice(-10)
              .reverse()
              .map((n, i) => (
                <li key={`${n.at}-${i}`}>
                  <span className="grow">{told(n, allowed.runs)}</span>
                  <small>{clock(n.at)}</small>
                </li>
              ))}
          </ul>
        </section>
      )}
      {run && (
        <details className="settings">
          <summary>Tell me when a file changes</summary>
          <form
            className="panel"
            onSubmit={(e) => {
              e.preventDefault();
              const name = file.trim();
              if (!name) return;
              void act("watch", () => pulse.watchFile(name)).then((ok) => {
                if (!ok) return;
                setWatched([...new Set([...watched, name])]);
                setFile("");
              });
            }}
          >
            <input
              type="text"
              aria-label="File in the folder"
              placeholder="build/report.txt"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              maxLength={1000}
              value={file}
              onChange={(e) => setFile(e.target.value)}
            />
            {watched.length > 0 && <small>Watching {watched.join(", ")}</small>}
            <button disabled={!file.trim() || !!busy}>Watch it</button>
          </form>
        </details>
      )}
      {ready && run && (
        <button
          className="quiet"
          disabled={!!busy}
          onClick={() => void act("setup", () => pulse.setUp(true))}
        >
          Approving doesn’t work? Set it up again
        </button>
      )}
      {(look || run || glass) && (
        <small className="until">
          Allowed until {clock(Math.max(...allowed.leases.map((l) => l.until)))}
          . The computer shows that this is on, and can end it at any time.
        </small>
      )}
    </main>
  );
}

export function ReachSettings({ bloop }: { bloop: Bloop }) {
  const [problem, setProblem] = useState("");
  return (
    <details className="settings" data-reach-settings>
      <summary>Bloop Reach{bloop.reach ? " · On" : ""}</summary>
      <div className="panel">
        <label className="switch">
          <span className="grow">Bloop Reach</span>
          <input
            type="checkbox"
            role="switch"
            checked={bloop.reach}
            onChange={(e) =>
              setProblem(
                bloop.setReach(e.target.checked)
                  ? ""
                  : "This browser won’t remember that, so nothing changed.",
              )
            }
          />
        </label>
        <small>
          Check on your own computer, use one of its windows, and approve
          commands for it from here. It
          has to be turned on there too, and allowed each time.
        </small>
        {problem && (
          <small className="bad" role="alert">
            {problem}
          </small>
        )}
      </div>
    </details>
  );
}
