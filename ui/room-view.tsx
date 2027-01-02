// What a person sees of a conversation with a computer: everything that happened,
// newest at the end, and one place to say what is next.
import {
  lazy,
  memo,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  AppWindow,
  ArrowUp,
  Check,
  FileText,
  Folder,
  ShieldQuestion,
  Square,
  SquareTerminal,
  Undo2,
  X,
} from "lucide-react";
import { plainText, Screen, type Span } from "./ansi";
import { exact } from "./exact";
import {
  lasted,
  Room,
  size,
  tidy,
  WHY,
  type Block,
  type Mode,
  type ModelNow,
  type Yes,
} from "./room";
import "./room.css";

// A newer version may have been published while this page was open. Then the file this
// one would load now is gone, and only a fresh start helps.
const GONE = "This couldn’t be loaded. Close Bloop and open it again.";
const terminalFile = () =>
  import("./terminal").catch(() => {
    throw new Error(GONE);
  });
const TerminalView = lazy(() =>
  import("./terminal").catch(() => ({
    default: () => (
      <p className="bad" role="alert">
        {GONE}
      </p>
    ),
  })),
);

const MODES: [Mode, string, string][] = [
  ["plan", "Plan", "Looks and tells you what it would do. Changes nothing."],
  ["normal", "Normal", "Does it, and asks you when something needs a yes."],
  [
    "autonomous",
    "On its own",
    "Never waits for you. What needs a yes is left for you at the end.",
  ],
];

function useAct() {
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState("");
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);
  async function act(name: string, f: () => Promise<unknown> | void) {
    setBusy(name);
    setProblem("");
    try {
      await f();
      return true;
    } catch (e) {
      if (alive.current)
        setProblem((e as Error)?.message || "That didn’t work. Try again.");
      return false;
    } finally {
      if (alive.current) setBusy("");
    }
  }
  return { problem, setProblem, busy, act };
}

/** How long something runs, counted on this device from when it saw it begin. */
function Clock({ block }: { block: Block }) {
  const seen = useRef(Date.now());
  const [, tick] = useState(0);
  useEffect(() => {
    if (block.until) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [block.until]);
  return (
    <>
      {lasted(
        block.until
          ? block.until - block.began
          : Date.now() -
              Math.min(
                seen.current,
                Math.max(block.began, seen.current - 86_400_000),
              ),
      )}
    </>
  );
}

const FEW = 14;
const Lines = memo(function Lines({ lines }: { lines: Span[][] }) {
  return (
    <>
      {lines.map((line, i) => (
        <div key={i}>
          {line.length
            ? line.map((s, j) => (
                <span
                  key={j}
                  style={{
                    color: s.style.fg,
                    background: s.style.bg,
                    fontWeight: s.style.bold ? 600 : undefined,
                    opacity: s.style.dim ? 0.7 : undefined,
                    fontStyle: s.style.italic ? "italic" : undefined,
                    textDecoration: s.style.under ? "underline" : undefined,
                  }}
                >
                  {s.text}
                </span>
              ))
            : "\u200b"}
        </div>
      ))}
    </>
  );
});
/** What a program wrote. A long one shows its end until somebody wants it all. */
function Output({ room, block }: { room: Room; block: Block }) {
  const screen = useRef({ s: new Screen(), at: 0, lines: [] as Span[][] });
  const [all, setAll] = useState(false);
  const [copied, setCopied] = useState(false);
  const pre = useRef<HTMLPreElement>(null);
  const more = room.outFrom(block.id, screen.current.at);
  if (more.next !== screen.current.at) {
    const now = screen.current;
    now.s.feed(more.text);
    now.at = more.next;
    now.lines = now.s.read();
  }
  const { lines, s } = screen.current;
  const live = block.state === "running";
  const long = lines.length > FEW;
  const shown = all || !long ? lines : lines.slice(-FEW);
  useLayoutEffect(() => {
    // Follows what is new, unless somebody scrolled up to read.
    const p = pre.current;
    if (p && live && p.scrollHeight - p.scrollTop - p.clientHeight < 120)
      p.scrollTop = p.scrollHeight;
  });
  if (!lines.length) return null;
  return (
    <>
      {(block.cut || s.gone > 0) && all && (
        <small>The beginning is no longer kept.</small>
      )}
      <pre ref={pre} tabIndex={0} aria-label="What it wrote">
        <Lines lines={shown} />
      </pre>
      <div className="rm-under">
        {long && (
          <button className="plain" onClick={() => setAll(!all)}>
            {all ? "Show less" : `Show all ${lines.length} lines`}
          </button>
        )}
        {!live && (
          <button
            className="plain"
            onClick={() =>
              void navigator.clipboard
                ?.writeText(plainText(lines))
                .then(() => setCopied(true))
                .catch(() => {})
            }
          >
            {copied ? "Copied" : "Copy"}
          </button>
        )}
      </div>
    </>
  );
}
const ended = (b: Block) =>
  b.state === "running"
    ? "Running"
    : b.state === "stopped"
      ? "Stopped"
      : b.state === "failed"
        ? "Could not start"
        : b.code
          ? `Failed with ${b.code}`
          : "Done";

function RunBlock({ room, block, act }: Part) {
  const [line, setLine] = useState("");
  const live = block.state === "running";
  const bad = !live && (block.state === "failed" || !!block.code);
  const quiet = useQuiet(room.out(block.id).length, live);
  return (
    <article className={`rm-run${bad ? " bad" : ""}`} aria-label="Command">
      <header>
        <code>{exact(block.text)}</code>
        <small role="status">
          {live ? <i className="rm-spin" /> : bad ? <X /> : <Check />}
          {ended(block)} · <Clock block={block} />
        </small>
        {live && (
          <button
            aria-label="Stop this command"
            onClick={() => act("stop", () => room.halt(block.id))}
          >
            <Square /> Stop
          </button>
        )}
      </header>
      {block.folder && block.folder !== room.now?.folder && (
        <small className="rm-in clip">
          {tidy(block.folder, room.now?.home ?? "")}
        </small>
      )}
      <Output room={room} block={block} />
      {live && !block.of && (quiet || line) && (
        <form
          className="rm-type"
          onSubmit={(e) => {
            e.preventDefault();
            room.type(block.id, `${line}\r`);
            setLine("");
          }}
        >
          <input
            type="text"
            aria-label="Answer this command"
            placeholder="Type an answer"
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            value={line}
            onChange={(e) => setLine(e.target.value)}
          />
          <button>Send</button>
        </form>
      )}
    </article>
  );
}
/** It runs and wrote nothing for a moment, so it may be waiting for somebody. */
function useQuiet(wrote: number, live: boolean) {
  const [quiet, setQuiet] = useState(false);
  useEffect(() => {
    setQuiet(false);
    if (!live) return;
    const t = setTimeout(() => setQuiet(true), 1500);
    return () => clearTimeout(t);
  }, [wrote, live]);
  return quiet;
}

/** Words of a model: plain, with `code` and **weight**, and never a link or a
    picture that something it read could have put there. */
function Words({ text }: { text: string }) {
  const parts = text.split(/(```[\s\S]*?(?:```|$)|`[^`\n]+`|\*\*[^*\n]+\*\*)/g);
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith("```") ? (
          <pre key={i}>{p.replace(/^```\w*\n?|\n?```$/g, "")}</pre>
        ) : p.startsWith("`") && p.length > 2 ? (
          <code key={i}>{p.slice(1, -1)}</code>
        ) : p.startsWith("**") && p.length > 4 ? (
          <strong key={i}>{p.slice(2, -2)}</strong>
        ) : (
          p
        ),
      )}
    </>
  );
}
type Part = {
  room: Room;
  block: Block;
  act: (name: string, f: () => Promise<unknown> | void) => Promise<boolean>;
  windows?: () => void;
  terminal: (id: string) => void;
};
function OneBlock(p: Part) {
  const { room, block: b, act, windows, terminal } = p;
  switch (b.kind) {
    case "run":
      return <RunBlock {...p} />;
    case "asked": {
      const live = b.state === "running";
      const mode = MODES.find((m) => m[0] === b.more)?.[1];
      return (
        <article className="rm-asked" aria-label="You asked">
          <p>{exact(b.text)}</p>
          <small role="status">
            {live && <i className="rm-spin" />}
            {live
              ? "Working"
              : b.state === "ended"
                ? "Done"
                : b.state === "stopped"
                  ? "Stopped"
                  : "Not finished"}
            {" · "}
            <Clock block={b} />
            {mode && ` · ${mode}`}
            {!live &&
              !!b.changed &&
              ` · ${b.changed} file${b.changed === 1 ? "" : "s"} changed`}
          </small>
          {live ? (
            <button onClick={() => act("stop", () => room.halt(b.id))}>
              <Square /> Stop
            </button>
          ) : (
            b.undo && (
              <button onClick={() => act("undo", () => room.undo(b.id))}>
                <Undo2 /> Undo this task
              </button>
            )
          )}
        </article>
      );
    }
    case "says": {
      const text = room.out(b.id).trim();
      return text ? (
        <div className="rm-says">
          <Words text={exact(text)} />
        </div>
      ) : null;
    }
    case "terminal": {
      const live = b.state === "running";
      return (
        <article className="rm-line">
          <SquareTerminal />
          <span className="grow">
            Terminal
            <small>{live ? "Open" : "Closed"}</small>
          </span>
          <button onClick={() => terminal(b.id)}>
            {live ? "Show" : "Look back"}
          </button>
          {live && (
            <button onClick={() => act("stop", () => room.halt(b.id))}>
              Close it
            </button>
          )}
        </article>
      );
    }
    case "did":
      return b.more ? (
        <details className="rm-did">
          <summary>
            <FileText /> <span className="clip">{exact(b.text)}</span>
          </summary>
          <pre>
            {b.more.split("\n").map((l, i) => (
              <div
                key={i}
                className={l[0] === "+" ? "add" : l[0] === "-" ? "del" : ""}
              >
                {exact(l) || "\u200b"}
              </div>
            ))}
          </pre>
        </details>
      ) : (
        <p className="rm-did">
          <FileText /> <span className="clip">{exact(b.text)}</span>
        </p>
      );
    case "opened":
      return (
        <article className="rm-line">
          <AppWindow />
          <span className="grow clip">
            {b.more === "page" ? "Showed" : "Opened"} {exact(b.text)}
          </span>
          {windows && b.more !== "page" && (
            <button onClick={windows}>See its window</button>
          )}
        </article>
      );
    case "asks":
      return (
        <article className={`rm-asks ${b.state}`} aria-label="Needs your yes">
          <strong>
            <ShieldQuestion />
            {b.state === "waiting"
              ? "Needs your yes"
              : b.state === "yes"
                ? "You said yes"
                : "Not done"}
          </strong>
          {b.more && <p>{exact(b.more)}</p>}
          <code>{exact(b.text)}</code>
          {b.state === "waiting" && (
            <div className="rm-pair">
              <button onClick={() => act("refuse", () => room.refuse(b.id))}>
                Don’t
              </button>
              <button
                className="primary"
                onClick={() => act("review", () => room.review(b))}
              >
                Review
              </button>
            </div>
          )}
        </article>
      );
    default:
      return (
        <p className={`rm-note ${b.state === "failed" ? "bad" : ""}`}>
          {exact(b.text)}
        </p>
      );
  }
}

/** The one thing that waits for a yes, to the letter. Nothing else can be done
    meanwhile. */
export function YesSheet({
  room,
  yes,
  name,
}: {
  room: Room;
  yes: Yes;
  name: string;
}) {
  const { problem, busy, act } = useAct();
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, []);
  const over = Date.now() > yes.ends;
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    // All of it: the buttons are at its end.
    title.current?.parentElement?.scrollIntoView({ block: "nearest" });
  }, [yes]);
  const terminal = yes.kind === "terminal";
  return (
    <section className="rm-yes" role="group" aria-label="Say yes or no">
      <h2 ref={title} tabIndex={-1}>
        {terminal ? `Open a terminal on ${name}?` : `Run this on ${name}?`}
      </h2>
      {terminal ? (
        <p>
          Whatever you type there runs at once, as you, without another
          question.
        </p>
      ) : (
        <>
          <pre>{exact(yes.line)}</pre>
          <p>{WHY[yes.why ?? ""] ?? (yes.why ? exact(yes.why) : "")}</p>
        </>
      )}
      <small className="clip">
        In {tidy(yes.folder, room.now?.home ?? "")}
      </small>
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {over && (
        <p className="bad" role="alert">
          That took more than five minutes. Go back and try again.
        </p>
      )}
      <div className="rm-pair">
        <button disabled={!!busy} onClick={() => room.drop()}>
          {terminal ? "Go back" : "Don’t run"}
        </button>
        <button
          className="primary"
          disabled={!!busy || over}
          onClick={() => act("yes", () => room.agree().then(() => {}))}
        >
          {busy ? "One moment…" : terminal ? "Open it" : "Run it"}
        </button>
      </div>
    </section>
  );
}

/** The model: what it is, what it costs, and the way to have or lose it. */
export function ModelSetup({
  room,
  model,
  name,
  done,
  close,
}: {
  room: Room;
  model: ModelNow;
  name: string;
  done?: () => void;
  /** Goes back to asking, where there is a model. */
  close?: () => void;
}) {
  const { problem, busy, act } = useAct();
  const [sure, setSure] = useState(false);
  const best = model.offers[0];
  // What Bloop was tried with comes first.
  const known = model.offers.flatMap((o) =>
    model.there.filter((m) => m.name === o.name),
  );
  const there = [...known, ...model.there.filter((m) => !known.includes(m))];
  const [chosen, choose] = useState("");
  const offer = model.offers.find((o) => o.name === chosen) ?? best;
  const look = () => act("look", () => room.model("look"));
  const alert = problem && (
    <p className="bad" role="alert">
      {problem}
    </p>
  );
  if (model.state === "getting") {
    const [got, all] = model.got;
    return (
      <section className="rm-model" aria-label="AI">
        <h2>Getting {model.name}</h2>
        <progress aria-label="Download" max={all || 1} value={got} />
        <small role="status">
          {size(got)} of {size(all)}. {name} does this by itself, so you can
          close this page.
        </small>
        {alert}
        <button
          disabled={!!busy}
          onClick={() => act("cancel", () => room.model("cancel"))}
        >
          Cancel
        </button>
      </section>
    );
  }
  if (model.state === "ready")
    return (
      <section className="rm-model" aria-label="AI">
        <div className="rm-line">
          <h2 className="grow">AI on {name}</h2>
          {close && <button onClick={close}>Close</button>}
        </div>
        <p>
          <strong>{model.name}</strong> runs on {name} alone. What you ask never
          leaves it.
        </p>
        {model.there.length > 1 && (
          <label className="field">
            Another one that is there
            <select
              value={model.name}
              disabled={!!busy}
              onChange={(e) =>
                act("use", () => room.model("use", e.target.value))
              }
            >
              {model.there.map((m) => (
                <option key={m.name} value={m.name}>
                  {m.name} · {size(m.size)}
                </option>
              ))}
            </select>
          </label>
        )}
        {alert}
        {sure ? (
          <>
            <p>
              This deletes {model.name} from {name}. Other apps there that use
              it lose it too.
            </p>
            <div className="rm-pair">
              <button onClick={() => setSure(false)}>Keep it</button>
              <button
                className="danger"
                disabled={!!busy}
                onClick={() =>
                  act("remove", () => room.model("remove", model.name)).then(
                    () => setSure(false),
                  )
                }
              >
                Delete it
              </button>
            </div>
          </>
        ) : (
          <div className="rm-pair">
            <button
              disabled={!!busy}
              onClick={() => act("off", () => room.model("off")).then(done)}
            >
              Turn AI off
            </button>
            <button disabled={!!busy} onClick={() => setSure(true)}>
              Delete the model
            </button>
          </div>
        )}
      </section>
    );
  return (
    <section className="rm-model" aria-label="AI">
      <h2>Ask in plain words</h2>
      <p>
        A free AI model on {name} can do things for you: find files, change
        them, run commands, open apps. It runs on {name} alone, needs no
        account, and nothing you ask leaves it. Commands, Terminal and Windows
        work without it.
      </p>
      {alert}
      {model.state === "off" ? (
        <button className="primary" disabled={!!busy} onClick={look}>
          {busy ? "Looking…" : "See what it needs"}
        </button>
      ) : model.state === "missing" ? (
        <>
          <p>
            It needs Ollama, a free program that runs models. Bloop installs
            nothing itself. On {name}, get it from <strong>ollama.com</strong>,
            open it once, then look again.
          </p>
          <button className="primary" disabled={!!busy} onClick={look}>
            {busy ? "Looking…" : "Look again"}
          </button>
        </>
      ) : (
        <>
          {model.there.length > 0 && (
            <div className="rm-there">
              <small>Already on {name}, nothing to download:</small>
              {there.map((m) => (
                <button
                  key={m.name}
                  className={m === known[0] ? "primary" : ""}
                  disabled={!!busy}
                  onClick={() =>
                    act(m.name, () => room.model("use", m.name)).then(
                      (ok) => ok && done?.(),
                    )
                  }
                >
                  {busy === m.name ? `Starting ${m.name}…` : `Use ${m.name}`}
                </button>
              ))}
            </div>
          )}
          {offer && !model.there.some((m) => m.name === offer.name) && (
            <>
              <label className="field">
                {model.there.length ? "Or download one" : "Model"}
                <select
                  value={offer.name}
                  onChange={(e) => choose(e.target.value)}
                >
                  {model.offers.map((o) => (
                    <option key={o.name} value={o.name}>
                      {o.name} · about {size(o.size)}
                      {o === best ? " · fits this computer" : ""}
                    </option>
                  ))}
                </select>
              </label>
              <small>
                About {size(offer.size)} once. {size(model.free)} are free on{" "}
                {name}. License: {offer.license}.
              </small>
              <button
                className={model.there.length ? "" : "primary"}
                disabled={!!busy}
                onClick={() => act("get", () => room.model("get", offer.name))}
              >
                Download {size(offer.size)}
              </button>
            </>
          )}
        </>
      )}
      {!model.boxed && model.state !== "off" && (
        <small>
          On this system the AI can’t be locked into one folder. So it changes
          files only with Bloop’s own tools, and asks you before any command
          that does more than look.
        </small>
      )}
      {model.trouble && (
        <p className="bad" role="alert">
          The last download ended: {exact(model.trouble)}
        </p>
      )}
    </section>
  );
}

export function RoomView({
  room,
  name,
  windows,
  status,
  draft,
}: {
  room: Room;
  name: string;
  /** Opens the list of windows, where windows can be seen. */
  windows?: () => void;
  /** How the computer is doing, on one line. */
  status?: ReactNode;
  /** What was typed, kept by whoever shows this. */
  draft: { current: { line: string; tab?: "ask" | "command"; mode?: Mode } };
}) {
  const { problem, setProblem, busy, act } = useAct();
  const { now, blocks, yes } = room;
  const ready = now?.model.state === "ready";
  const [tab, setTab] = useState(draft.current.tab);
  const asks = (tab ?? (ready ? "ask" : "command")) === "ask";
  const [line, setLine] = useState(draft.current.line);
  const [mode, setMode] = useState<Mode>(draft.current.mode ?? "normal");
  const [net, setNet] = useState(false);
  const [place, setPlace] = useState<string>();
  const [setup, setSetup] = useState(false);
  const [open, setOpen] = useState<string>();
  const [forget, setForget] = useState(false);
  const back = useRef<string[]>([]);
  const at = useRef(-1);
  const end = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const near = useRef(true);
  draft.current = { line, tab, mode };

  // The end stays in sight, unless somebody scrolled up to read.
  useLayoutEffect(() => {
    const l = list.current;
    if (l && near.current) l.scrollTop = l.scrollHeight;
  });
  // A terminal that was just opened is what the person wants to see.
  const terminals = blocks.filter((b) => b.kind === "terminal");
  const newest = terminals.at(-1);
  const known = useRef<string | undefined>(newest?.id);
  const wants = useRef(false);
  useEffect(() => {
    if (newest && newest.id !== known.current && wants.current) {
      setOpen(newest.id);
      wants.current = false;
    }
    known.current = newest?.id;
  }, [newest?.id]);

  if (!now) return <p className="rm-note">Looking…</p>;
  const shown = terminals.find((b) => b.id === open);
  if (shown) {
    const live = shown.state === "running";
    return (
      <div className="rm rm-full">
        <div className="rm-line">
          <SquareTerminal />
          <strong className="grow clip">
            {now.shell} on {name}
          </strong>
          {live && (
            <button onClick={() => act("stop", () => room.halt(shown.id))}>
              Close it
            </button>
          )}
          <button className="primary" onClick={() => setOpen(undefined)}>
            Back
          </button>
        </div>
        {!live && <p className="rm-note">This terminal is closed.</p>}
        <Suspense fallback={<p className="rm-note">Opening…</p>}>
          <TerminalView room={room} block={shown.id} live={live} />
        </Suspense>
      </div>
    );
  }
  const task = now.task ? blocks.find((b) => b.id === now.task) : undefined;
  const waiting = blocks.filter(
    (b) => b.kind === "asks" && b.state === "waiting",
  );
  const showSetup = asks && (!ready || setup);
  const submit = () => {
    const text = line.trim();
    if (!text || busy) return;
    near.current = true;
    if (!asks) {
      back.current = [text, ...back.current.filter((l) => l !== text)].slice(
        0,
        50,
      );
      at.current = -1;
    }
    // Gone at once, and back if it did not get there.
    setLine("");
    void act("send", () =>
      asks ? room.say(text, mode, net) : room.command(text),
    ).then((ok) => ok || setLine((l) => l || text));
  };
  return (
    <div
      className="rm"
      onPointerDown={() => room.touch()}
      onKeyDown={() => room.touch()}
    >
      {status}
      <div
        className="rm-list"
        ref={list}
        role="log"
        aria-label="What happened"
        onScroll={(e) => {
          const l = e.currentTarget;
          near.current = l.scrollHeight - l.scrollTop - l.clientHeight < 80;
        }}
      >
        {!blocks.length && (
          <p className="rm-note">
            Nothing yet. Type a command, or ask in plain words. Everything that
            happens on {name} shows here.
          </p>
        )}
        {blocks.map((b) => (
          <OneBlock
            key={b.id}
            room={room}
            block={b}
            act={act}
            windows={windows}
            terminal={setOpen}
          />
        ))}
        <div ref={end} />
      </div>
      {yes ? (
        <YesSheet room={room} yes={yes} name={name} />
      ) : (
        <div className="rm-say">
          {waiting.length > 0 && !task && (
            <small role="status">
              {waiting.length === 1
                ? "One thing waits for your yes above."
                : `${waiting.length} things wait for your yes above.`}
            </small>
          )}
          {problem && (
            <p className="bad" role="alert">
              {problem}
            </p>
          )}
          <div className="rm-tabs">
            <div role="tablist" aria-label="How to say it">
              {(["ask", "command"] as const).map((t) => (
                <button
                  key={t}
                  role="tab"
                  aria-selected={asks === (t === "ask")}
                  onClick={() => {
                    setTab(t);
                    setSetup(false);
                    setProblem("");
                  }}
                >
                  {t === "ask" ? "Ask" : "Command"}
                </button>
              ))}
            </div>
            <span className="grow" />
            <button
              disabled={!!busy}
              onClick={() => {
                wants.current = true;
                void act("terminal", async () => {
                  const l = list.current!;
                  const { fits } = await terminalFile();
                  const { rows, columns } = fits(l.clientWidth, l.clientHeight);
                  await room.terminal(rows, columns);
                });
              }}
            >
              <SquareTerminal /> Terminal
            </button>
            {windows && (
              <button onClick={windows}>
                <AppWindow /> Windows
              </button>
            )}
          </div>
          {showSetup ? (
            <ModelSetup
              room={room}
              model={now.model}
              name={name}
              done={() => setSetup(false)}
              close={ready ? () => setSetup(false) : undefined}
            />
          ) : (
            <form
              className="rm-ask"
              onSubmit={(e) => {
                e.preventDefault();
                submit();
              }}
            >
              <textarea
                aria-label={asks ? "What should be done?" : "Command"}
                className={asks ? "" : "code"}
                placeholder={
                  asks
                    ? "Put the screenshots on my desktop into a folder"
                    : now.system === "windows"
                      ? "Get-ChildItem"
                      : "git status"
                }
                rows={1}
                maxLength={4000}
                autoCapitalize={asks ? "sentences" : "none"}
                autoCorrect={asks ? undefined : "off"}
                autoComplete="off"
                spellCheck={asks}
                value={line}
                onChange={(e) => {
                  // Phones like to make quotes and dashes pretty.
                  const v = e.target.value;
                  setLine(
                    asks
                      ? v
                      : v
                          .replace(/[“”]/g, '"')
                          .replace(/[‘’]/g, "'")
                          .replace(/—/g, "--"),
                  );
                  setProblem("");
                }}
                onKeyDown={(e) => {
                  if (
                    e.key === "Enter" &&
                    !e.shiftKey &&
                    !e.nativeEvent.isComposing
                  ) {
                    e.preventDefault();
                    submit();
                  } else if (
                    !asks &&
                    !line.includes("\n") &&
                    ["ArrowUp", "ArrowDown"].includes(e.key)
                  ) {
                    const next = at.current + (e.key === "ArrowUp" ? 1 : -1);
                    if (next < -1 || next >= back.current.length) return;
                    e.preventDefault();
                    at.current = next;
                    setLine(back.current[next] ?? "");
                  }
                }}
              />
              {task && asks ? (
                <button
                  type="button"
                  aria-label="Stop the task"
                  className="rm-send"
                  onClick={() => act("stop", () => room.halt(task.id))}
                >
                  <Square />
                </button>
              ) : (
                <button
                  className="primary rm-send"
                  aria-label={asks ? "Ask" : "Run"}
                  disabled={!line.trim() || !!busy}
                >
                  <ArrowUp />
                </button>
              )}
            </form>
          )}
          {!showSetup && (
            <div className="rm-how">
              {place === undefined ? (
                <button
                  className="plain clip"
                  aria-label={`Folder: ${tidy(now.folder, now.home)}. Change it`}
                  onClick={() => setPlace(now.folder)}
                >
                  <Folder />
                  <span className="clip">{tidy(now.folder, now.home)}</span>
                </button>
              ) : (
                <form
                  className="rm-type"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void act("folder", () => room.folder(place)).then(
                      (ok) => ok && setPlace(undefined),
                    );
                  }}
                >
                  <input
                    type="text"
                    aria-label="Folder"
                    autoFocus
                    autoCapitalize="none"
                    autoCorrect="off"
                    spellCheck={false}
                    value={place}
                    onChange={(e) => setPlace(e.target.value)}
                  />
                  <button>Go there</button>
                  <button type="button" onClick={() => setPlace(undefined)}>
                    Cancel
                  </button>
                </form>
              )}
              {asks && place === undefined && (
                <>
                  <select
                    aria-label="How far it may go"
                    value={mode}
                    onChange={(e) => setMode(e.target.value as Mode)}
                  >
                    {MODES.map(([id, words]) => (
                      <option key={id} value={id}>
                        {words}
                      </option>
                    ))}
                  </select>
                  <label className="rm-net">
                    <input
                      type="checkbox"
                      checked={net}
                      onChange={(e) => setNet(e.target.checked)}
                    />
                    Internet
                  </label>
                  <button className="plain" onClick={() => setSetup(true)}>
                    AI
                  </button>
                </>
              )}
              {!asks && place === undefined && blocks.length > 0 && !task && (
                <button
                  className="plain"
                  onClick={() => {
                    if (!forget) return setForget(true);
                    setForget(false);
                    void act("clear", () => room.clear());
                  }}
                  onBlur={() => setForget(false)}
                >
                  {forget ? "Tap again to clear all" : "Clear"}
                </button>
              )}
            </div>
          )}
          {asks && !showSetup && (
            <small className="rm-hint">
              {MODES.find((m) => m[0] === mode)![2]}
              {net && " Its commands can use the internet."}
            </small>
          )}
        </div>
      )}
    </div>
  );
}
