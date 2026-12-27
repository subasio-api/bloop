// Bloop Reach on this computer: the sign that a device is allowed something,
// and the place to allow it, answer it and end it. While the module is off, or
// nothing is allowed, the main window shows none of this.
import { useState, type ReactNode } from "react";
import { Folder } from "lucide-react";
import { basename, clock } from "./format";
import type { PeopleView } from "./people-view";

export type Lease = {
  id: string;
  may: "look" | "run" | "glass";
  until: number;
  folders: string[];
};
export type Run = {
  id: string;
  words: string[];
  folder: string;
  began: number;
  state: "running" | "ended" | "stopped" | "failed";
  code: number | null;
};
export type Allowed = {
  key: string;
  leases: Lease[];
  offer: { kind: string; id: string; origin: string } | null;
  approves: string | null;
  runs: Run[];
  /** The program whose window it sees right now. */
  sees?: string | null;
};
/** The agent at this computer that the person let work. */
export type Agent = {
  /** The phone that says yes for it. */
  phone: string;
  /** What it calls itself; nothing before one was there. */
  name: string;
  state: "away" | "working" | "waiting" | "paused";
  says: string;
  until: number;
  /** What runs for it, until it has ended. */
  runs?: {
    id: string;
    program: string;
    began: number;
    state: "running" | "stopping";
  }[];
  /** What an agent starts to get here. */
  program: string | null;
};
export type Reach = {
  devices: Allowed[];
  agent?: Agent | null;
  /** The keys that stop everything; missing when another app has them. */
  shortcut: string | null;
  damaged: boolean;
};

/** The phones a person can let look after this computer: their own, saved. */
export const reachable = (
  people: PeopleView["people"] | undefined,
  phones: Set<string>,
  id: string,
) =>
  !!people?.some(
    (p) =>
      p.tier === "own" &&
      p.devices.some(
        (d) =>
          d.key === id && !d.replaces && (d.kind === "phone" || phones.has(id)),
      ),
  );

const LONG: Record<Lease["may"], [minutes: number, words: string][]> = {
  look: [
    [60, "1 hour"],
    [240, "4 hours"],
    [720, "12 hours"],
  ],
  run: [
    [15, "15 minutes"],
    [30, "30 minutes"],
    [60, "1 hour"],
  ],
  glass: [[20, "20 minutes"]],
};
/** What the core is asked to allow. */
export const allowing = (
  id: string,
  may: Lease["may"],
  minutes: number,
  folder?: string,
) => JSON.stringify({ id, may, minutes, ...(folder ? { folder } : {}) });

/** The words of a command, with what could be misread put in quotes. */
export const command = (words: string[]) =>
  words
    .map((w, i) => (i ? w : (basename(w) ?? w)))
    .map((w) => (/^[\w@%+=:,./-]+$/.test(w) ? w : JSON.stringify(w)))
    .join(" ");
/** How to tell an agent of this computer about Bloop, for the ones people use. */
export const connecting = (program: string): [who: string, text: string][] => [
  ["Claude Code", `claude mcp add --scope user bloop -- "${program}" --pilot`],
  ["Codex", `codex mcp add bloop -- "${program}" --pilot`],
  [
    "OpenCode",
    JSON.stringify({
      mcp: {
        bloop: { type: "local", command: [program, "--pilot"], enabled: true },
      },
    }),
  ],
];
export type AgentDoes = "allow" | "end" | "pause" | "resume";
const list = (names: string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
const running = (d: Allowed) => d.runs.filter((r) => r.state === "running");

/** Says that a device is allowed something, for as long as it is. */
export function ReachLive({
  reach,
  name,
  stop,
  manage,
  answer,
  agent,
}: {
  reach: Reach | undefined;
  name: (id: string) => string;
  stop: () => unknown;
  /** Missing where the place to manage it is already open. */
  manage?: (id: string) => unknown;
  answer: (id: string, key: string, yes: boolean) => unknown;
  agent: (what: AgentDoes) => unknown;
}) {
  if (!reach?.devices.length) return null;
  const busy =
    reach.devices.flatMap(running).length + (reach.agent?.runs?.length ?? 0);
  const may = (what: Lease["may"]) =>
    reach.devices.some((d) => d.leases.some((l) => l.may === what));
  const helper = reach.agent;
  const can = [
    may("glass") && "see and use windows here",
    may("run") && "ask to run commands here",
  ].filter((x) => x !== false);
  return (
    <>
      <aside role="status" className="reach-live" aria-label="Reach is live">
        <i aria-hidden="true" />
        <div>
          <strong>Reach is live</strong>
          <small>
            {list(reach.devices.map((d) => name(d.key)))} can{" "}
            {can.join(" and ") || "see how this computer is doing"}
            {busy ? ` · ${busy} command${busy === 1 ? "" : "s"} running` : ""}
          </small>
          {reach.devices.map(
            (d) =>
              d.sees && (
                <small key={d.key}>
                  {name(d.key)} sees your {d.sees} window now
                </small>
              ),
          )}
          {helper && helper.state !== "away" && (
            <small>
              {helper.name || "An agent"}{" "}
              {helper.state === "paused"
                ? helper.runs?.length
                  ? "is being stopped"
                  : "waits until you let it go on"
                : helper.state === "waiting"
                  ? `waits for a yes on ${name(helper.phone)}`
                  : "is working here"}
            </small>
          )}
        </div>
        {helper && helper.state !== "away" && (
          <button
            onClick={() =>
              agent(helper.state === "paused" ? "resume" : "pause")
            }
          >
            {helper.state === "paused" ? "Let it go on" : "Take over"}
          </button>
        )}
        {manage && (
          <button
            className="plain"
            onClick={() => manage(reach.devices[0].key)}
          >
            Details
          </button>
        )}
        <button className="danger" onClick={stop}>
          Stop now
        </button>
      </aside>
      {reach.devices.map(
        (d) =>
          d.offer && (
            <aside role="alert" key={d.offer.id}>
              <div>
                <strong>Let {name(d.key)} approve commands?</strong>
                <small>
                  {d.offer.kind === "passkey"
                    ? "It will ask for your face, fingerprint or passcode each time."
                    : "It made a key for this that stays in its browser."}{" "}
                  Allow this only if you have it in your hand.
                </small>
              </div>
              <span className="actions">
                <button onClick={() => answer(d.key, d.offer!.id, false)}>
                  Not now
                </button>
                <button
                  className="primary"
                  onClick={() => answer(d.key, d.offer!.id, true)}
                >
                  Allow
                </button>
              </span>
            </aside>
          ),
      )}
    </>
  );
}

function Permission({
  may,
  title,
  children,
  lease,
  allow,
}: {
  may: Lease["may"];
  title: string;
  children: ReactNode;
  lease: Lease | undefined;
  allow: (minutes: number) => unknown;
}) {
  const [minutes, choose] = useState(LONG[may][0][0]);
  return (
    <section className="reach-part">
      <h3>{title}</h3>
      <small>{children}</small>
      {lease ? (
        <p>
          <strong>Allowed until {clock(lease.until)}</strong>
          {may === "glass" && (
            <small>Later while it is used, and never past four hours</small>
          )}
          {lease.folders[0] && (
            <small className="clip">In {lease.folders[0]}</small>
          )}
        </p>
      ) : (
        <div className="line">
          {LONG[may].length > 1 && (
            <select
              aria-label={`${title}: how long`}
              value={minutes}
              onChange={(e) => choose(Number(e.target.value))}
            >
              {LONG[may].map(([m, words]) => (
                <option key={m} value={m}>
                  {words}
                </option>
              ))}
            </select>
          )}
          <button className="primary" onClick={() => allow(minutes)}>
            {may === "run" && <Folder />}
            {may === "run"
              ? "Choose a folder and allow"
              : may === "glass"
                ? "Allow for 20 minutes"
                : "Allow"}
          </button>
        </div>
      )}
    </section>
  );
}

/** One program that runs, with the way to end it. */
function RunLine({
  words,
  began,
  ends,
  stop,
}: {
  words: string;
  began: number;
  ends?: boolean;
  stop: () => unknown;
}) {
  return (
    <div className="line">
      <div className="grow">
        <code className="clip">{words}</code>
        <small>{ends ? "Stopping…" : `Running since ${clock(began)}`}</small>
      </div>
      <button disabled={ends} onClick={stop}>
        Stop
      </button>
    </div>
  );
}

function AgentPart({
  agent,
  name,
  does,
  stopRun,
  copy,
}: {
  agent: Agent | undefined;
  name: string;
  does: (what: AgentDoes) => unknown;
  stopRun: (run: string) => unknown;
  copy: (text: string) => Promise<unknown>;
}) {
  const [copied, setCopied] = useState("");
  return (
    <section className="reach-part" aria-label="Let an agent help">
      <h3>Let an agent help</h3>
      <small>
        An agent that you already use on this computer, such as Claude Code, can
        read your windows without asking, but never a browser, a password
        manager or a file with secrets. What it reads goes wherever that agent
        sends it. You approve each click, text and command on {name}.
      </small>
      {!agent ? (
        <div className="line">
          <button className="primary" onClick={() => does("allow")}>
            Let an agent help
          </button>
        </div>
      ) : (
        <>
          <p role="status">
            <strong>
              {agent.state === "away"
                ? "No agent is here yet"
                : agent.state === "paused"
                  ? agent.runs?.length
                    ? `Stopping what ${agent.name || "the agent"} runs`
                    : `${agent.name || "The agent"} waits for you`
                  : `${agent.name || "An agent"} is here`}
            </strong>
            {agent.says && agent.state !== "away" && (
              <small>It says: {agent.says}</small>
            )}
            <small>Until {clock(agent.until)}</small>
          </p>
          {agent.runs?.map((r) => (
            <RunLine
              key={r.id}
              words={r.program}
              began={r.began}
              ends={r.state === "stopping" || agent.state === "paused"}
              stop={() => stopRun(r.id)}
            />
          ))}
          <div className="line">
            {agent.state !== "away" && (
              <button
                onClick={() =>
                  does(agent.state === "paused" ? "resume" : "pause")
                }
              >
                {agent.state === "paused" ? "Let it go on" : "Take over"}
              </button>
            )}
            <button onClick={() => does("end")}>End for the agent</button>
          </div>
          {agent.program && (
            <details open={agent.state === "away"}>
              <summary>Connect your agent once</summary>
              {connecting(agent.program).map(([who, text]) => (
                <div className="line" key={who}>
                  <div className="grow">
                    <small>
                      {who === "OpenCode"
                        ? "OpenCode, also with Ollama or llama-server: in opencode.json"
                        : `${who}: in a terminal`}
                    </small>
                    <code className="clip">{text}</code>
                  </div>
                  <button
                    aria-label={`Copy for ${who}`}
                    onClick={() => void copy(text).then(() => setCopied(who))}
                  >
                    {copied === who ? "Copied" : "Copy"}
                  </button>
                </div>
              ))}
            </details>
          )}
        </>
      )}
    </section>
  );
}

/** What one device may do here, and the way to change it. */
export function ReachDevice({
  reach,
  id,
  name,
  allow,
  end,
  stopRun,
  newRecord,
  agent,
  copy,
}: {
  reach: Reach;
  id: string;
  name: string;
  allow: (may: Lease["may"], minutes: number) => unknown;
  end: () => unknown;
  stopRun: (run: string) => unknown;
  newRecord: () => unknown;
  agent: (what: AgentDoes) => unknown;
  copy: (text: string) => Promise<unknown>;
}) {
  const device = reach.devices.find((d) => d.key === id);
  const lease = (may: Lease["may"]) =>
    device?.leases.find((l) => l.may === may);
  const now = device ? running(device) : [];
  return (
    <div className="reach">
      <p>
        {device
          ? `${name} is allowed what you chose here, and nothing else. It ends by itself.`
          : `${name} is allowed nothing. What you allow here ends by itself.`}
      </p>
      {reach.damaged && (
        <aside role="alert">
          <div>
            Reach’s record on this computer was changed or damaged. The old one
            is kept beside the new one.
          </div>
          <button onClick={newRecord}>Start a new record</button>
        </aside>
      )}
      <Permission
        may="look"
        title="See how this computer is doing"
        lease={lease("look")}
        allow={(m) => allow("look", m)}
      >
        How busy it is, its memory and disk, and the names of programs. Never
        what is on the screen.
      </Permission>
      <Permission
        may="run"
        title="Run commands you approve"
        lease={lease("run")}
        allow={(m) => allow("run", m)}
      >
        They start in one folder, but can reach whatever you can. You approve
        each one on {name}, so approve only what you know.
      </Permission>
      <Permission
        may="glass"
        title="See and use a window"
        lease={lease("glass")}
        allow={(m) => allow("glass", m)}
      >
        One window at a time, never a browser, a password manager or a file with
        secrets. It ends 20 minutes after it was last used. Move your mouse and
        you are in charge again at once.
      </Permission>
      {lease("run") && !device?.offer && (
        <small role="status">
          {device?.approves
            ? `You approve on ${name}.`
            : `Open Reach on ${name} to set up approving.`}
        </small>
      )}
      {lease("run") && device?.approves && (
        <AgentPart
          agent={reach.agent?.phone === id ? reach.agent : undefined}
          name={name}
          does={agent}
          stopRun={stopRun}
          copy={copy}
        />
      )}
      {now.map((r) => (
        <RunLine
          key={r.id}
          words={command(r.words)}
          began={r.began}
          stop={() => stopRun(r.id)}
        />
      ))}
      {device && (
        <button className="wide" onClick={end}>
          End for {name}
        </button>
      )}
      <small>
        {reach.shortcut
          ? `To stop everything at once, press ${reach.shortcut}, or choose Stop Reach now from the Bloop icon beside the clock.`
          : "To stop everything at once, choose Stop Reach now from the Bloop icon beside the clock. Another app uses the shortcut for it."}
      </small>
    </div>
  );
}
