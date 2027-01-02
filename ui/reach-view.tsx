// Bloop Reach on this computer: the sign that a device is allowed something,
// and the place to allow it, answer it and end it. While the module is off, or
// nothing is allowed, the main window shows none of this.
import { useState, type ReactNode } from "react";
import { Folder } from "lucide-react";
import { basename, clock } from "./format";
import { GlassAllow } from "./glass-connect";
import type { PeopleView } from "./people-view";

export type Lease = {
  id: string;
  may: "all" | "look" | "run" | "glass";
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
  /** Its person unlocked it there just now. */
  open?: boolean;
  offer: { kind: string; id: string; origin: string } | null;
  approves: string | null;
  runs: Run[];
  /** The program whose window it sees right now. */
  sees?: string | null;
  /** The person here said yes to all of the screen, too. */
  screen?: boolean;
  /** It sees and uses all of this computer right now. */
  uses?: boolean;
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
  /** A command or a task goes on, also after the device that began it locked. */
  works?: boolean;
  /** This computer can show a computer of the person's all of its screen. */
  screen?: boolean;
  /** This computer can show another one's. */
  sees?: boolean;
  agent?: Agent | null;
  /** The keys that stop everything; missing when another app has them. */
  shortcut: string | null;
  damaged: boolean;
};

/** Whether a device is one the person can let in: their own, with no doubt. */
export const reachable = (
  people: PeopleView["people"] | undefined,
  id: string,
) =>
  !!people?.some(
    (p) =>
      p.tier === "own" && p.devices.some((d) => d.key === id && !d.replaces),
  );
/** Something can happen here right now, and not only after an unlock there. */
export const liveOnes = (reach: Reach | undefined) =>
  (reach?.devices ?? []).filter(
    (d) => d.open || reach!.works || d.leases.some((l) => l.may !== "all"),
  );

const LONG: [minutes: number, words: string][] = [
  [15, "15 minutes"],
  [30, "30 minutes"],
  [60, "1 hour"],
];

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
  if (!reach) return null;
  const live = liveOnes(reach);
  const busy = live.flatMap(running).length + (reach.agent?.runs?.length ?? 0);
  const helper = reach.agent;
  const using = live.filter((d) => d.open);
  return (
    <>
      {live.length > 0 && (
        <aside role="status" className="reach-live" aria-label="Reach is live">
          <i aria-hidden="true" />
          <div>
            <strong>Reach is live</strong>
            <small>
              {using.length
                ? `${list(using.map((d) => name(d.key)))} can use this computer now`
                : live.some((d) => d.leases.some((l) => l.may !== "all"))
                  ? `${list(live.map((d) => name(d.key)))} can approve what an agent does here`
                  : "Something that was started still runs here"}
              {busy ? ` · ${busy} command${busy === 1 ? "" : "s"} running` : ""}
            </small>
            {live.map(
              (d) =>
                d.uses && (
                  <small key={d.key}>
                    {name(d.key)} sees and uses this whole computer now. Move
                    the mouse to take over.
                  </small>
                ),
            )}
            {live.map(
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
            <button className="plain" onClick={() => manage(live[0].key)}>
              Details
            </button>
          )}
          <button className="danger" onClick={stop}>
            Stop now
          </button>
        </aside>
      )}
      {reach.devices.map(
        (d) =>
          d.offer && (
            <aside role="alert" key={d.offer.id}>
              <div>
                <strong>Is this {name(d.key)}?</strong>
                <small>
                  It wants to say yes for you here. Allow this only if you have
                  it in front of you and just asked for it there.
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
    <section aria-label="Let an agent help">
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

/** The other way to have an AI work here: one the person already uses, which asks
    their phone for a yes to each step. */
function OtherAgent({
  lease,
  approves,
  name,
  allow,
  end,
  children,
}: {
  lease: Lease | undefined;
  approves: boolean;
  name: string;
  allow: (minutes: number) => unknown;
  /** Takes it back, where nothing else would go with it. */
  end?: () => unknown;
  children: ReactNode;
}) {
  const [minutes, choose] = useState(LONG[0][0]);
  return (
    <details className="reach-part">
      <summary>Use Claude Code or another agent instead</summary>
      {lease ? (
        <p>
          <strong>Allowed until {clock(lease.until)}</strong>
          {lease.folders[0] && (
            <small className="clip">In {lease.folders[0]}</small>
          )}
          {end && <button onClick={end}>Take it back</button>}
        </p>
      ) : (
        <>
          <p>
            Choose the folder it works in. {name} then approves each command,
            click and text of it.
          </p>
          <div className="line">
            <select
              aria-label="How long"
              value={minutes}
              onChange={(e) => choose(Number(e.target.value))}
            >
              {LONG.map(([m, words]) => (
                <option key={m} value={m}>
                  {words}
                </option>
              ))}
            </select>
            <button onClick={() => allow(minutes)}>
              <Folder /> Choose a folder
            </button>
          </div>
        </>
      )}
      {lease && !approves && (
        <small role="status">Open Reach on {name} to set up approving.</small>
      )}
      {children}
    </details>
  );
}

/** What one device may do here, and the way to change it. */
export function ReachDevice({
  reach,
  id,
  name,
  phone,
  allow,
  allowAgent,
  allowScreen,
  end,
  stopRun,
  newRecord,
  agent,
  copy,
}: {
  reach: Reach;
  id: string;
  name: string;
  phone: boolean;
  allow: () => unknown;
  allowAgent: (minutes: number) => unknown;
  /** All of the screen, or no longer. */
  allowScreen: (yes: boolean) => unknown;
  end: () => unknown;
  stopRun: (run: string) => unknown;
  newRecord: () => unknown;
  agent: (what: AgentDoes) => unknown;
  copy: (text: string) => Promise<unknown>;
}) {
  const device = reach.devices.find((d) => d.key === id);
  const all = device?.leases.find((l) => l.may === "all");
  const run = device?.leases.find((l) => l.may === "run");
  const approves = !!device?.approves;
  return (
    <div className="reach">
      <p>
        {all
          ? `${name} may use this computer until you turn it off.`
          : run
            ? `${name} may only say yes to what an agent does here.`
            : `${name} is allowed nothing here.`}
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
      <small>
        Allowed, it can run commands, use windows, open apps and give the AI
        here a task, as you. First you unlock it there with{" "}
        {phone
          ? "your face, fingerprint or passcode"
          : "your fingerprint or password"}
        , and it locks again after 15 minutes without use.
        {!device?.screen &&
          " Windows of browsers and password managers are never shown."}
      </small>
      {all ? (
        <button className="wide" onClick={end}>
          Turn off for {name}
        </button>
      ) : (
        <button className="primary wide" onClick={allow}>
          Allow {name}
        </button>
      )}
      {all && !phone && reach.screen && (
        <GlassAllow
          name={name}
          allowed={!!device?.screen}
          uses={!!device?.uses}
          allow={allowScreen}
        />
      )}
      {(device ? running(device) : []).map((r) => (
        <RunLine
          key={r.id}
          words={command(r.words)}
          began={r.began}
          stop={() => stopRun(r.id)}
        />
      ))}
      {phone && (
        <OtherAgent
          lease={run}
          approves={approves}
          name={name}
          allow={allowAgent}
          end={all ? undefined : end}
        >
          {run && approves && (
            <AgentPart
              agent={reach.agent?.phone === id ? reach.agent : undefined}
              name={name}
              does={agent}
              stopRun={stopRun}
              copy={copy}
            />
          )}
        </OtherAgent>
      )}
      <small>
        {reach.shortcut
          ? `To stop everything and take back all permissions, press ${reach.shortcut}, or choose Stop Reach now from the Bloop icon beside the clock.`
          : "To stop everything and take back all permissions, choose Stop Reach now from the Bloop icon beside the clock. Another app uses the shortcut for it."}
      </small>
    </div>
  );
}
