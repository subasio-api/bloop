// A conversation as it is read, on the computer and on the phone: who said
// what and when, what was put on it, and what can be done with it. Where the
// words come from and go to is for whoever shows it.
import {
  Fragment,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Copy,
  CornerUpLeft,
  Ellipsis,
  Pencil,
  SmilePlus,
  Trash2,
} from "lucide-react";
import { EmojiPicker, QUICK } from "./emoji";
import { clock, day } from "./format";
import {
  TEXT_MAX,
  chars,
  following,
  mention,
  standing,
  type Change,
  type Delivery,
  type Message,
  type Reaction,
  type Standing,
} from "./message-rules";
import { Rich, called, pieces } from "./rich";
import { list } from "./talks";
import "./chat-lines.css";
import type { Voice } from "./voice-player";

/** What is shown of a message, whatever else the page knows about it. */
export type Line = {
  seq: number;
  mine: boolean;
  /** The device it came from. */
  author?: string;
  known: boolean;
  text: string;
  at: number;
  quote?: { mine: boolean; text: string; author?: string } | null;
  to: Delivery[];
  edited: boolean;
  gone: boolean;
  reactions: Reaction[];
  follows: Delivery[];
  files?: { name: string } | null;
  voice?: Voice | null;
  news?: boolean;
};
export type Can<M> = {
  change(m: M, change: Change): Promise<unknown>;
  reply(m: M): void;
  /** Write it again: it did not arrive, or nobody knows. */
  again?(m: M): void;
  copy(text: string): Promise<unknown>;
  /** Nothing can be written here any more. What is here can be read. */
  over?: boolean;
};

/** Whether these words call the person who is called `me`. */
const calls = (text: string, me?: string) =>
  !!me &&
  text.includes("@") &&
  called(pieces(text), [me, "everyone"]).some(
    (p) => typeof p !== "string" && p.is === "call",
  );
const named = (m: Line) => mention(m as unknown as Message).slice(0, 60);
/** Messages this close together from one person stand under one name. */
const TOGETHER = 7 * 60 * 1000;
const TONES = 6;
const tone = (name: string) =>
  [...name].reduce((n, c) => (n * 31 + c.codePointAt(0)!) % 9973, 7) % TONES;

/** The first letter of a name on a quiet color of its own. */
export function Avatar({
  name,
  there,
  many,
}: {
  name: string;
  there?: boolean;
  /** A group is no person, and has corners. */
  many?: boolean;
}) {
  return (
    <span
      className={`avatar tone-${tone(name)}${many ? " many" : ""}`}
      aria-hidden="true"
    >
      {([...name.trim()][0] ?? "?").toUpperCase()}
      {there && <i />}
    </span>
  );
}
export function ChatLines<M extends Line>({
  lines,
  who,
  name = () => who,
  names,
  me,
  stand = (to, now) => standing(to, who, now),
  follow = (m) => following(m, who),
  fresh,
  sought,
  can,
  open,
  touch = false,
  heading: Heading = "h3",
  editing,
  edit,
  children,
}: {
  lines: M[];
  /** Whom the conversation is with. */
  who: string;
  /** The name behind one of their devices. */
  name?: (device: string) => string;
  /** Who can be called with `@` here, and what this person is called. */
  names?: string[];
  me?: string;
  /** How one of mine stands, and an edit or deletion of one. */
  stand?: (to: Delivery[], now: number) => Standing;
  follow?: (m: M) => string;
  /** The first message nobody has looked at yet. */
  fresh?: number;
  sought?: number;
  /** What can be done with a message; nothing while it is not allowed. */
  can?: Can<M>;
  open?: (url: string) => void;
  /** Fingers have nothing to hover with. */
  touch?: boolean;
  heading?: "h2" | "h3";
  /** The message whose words are being changed. */
  editing?: number;
  edit(seq?: number): void;
  /** The files or the sound of a message. */
  children(m: M): ReactNode;
}) {
  const [more, setMore] = useState<number>();
  const now = Date.now();
  // Where all is well it is said once, under the last one it is true for.
  const said = new Set<string>();
  const stands = new Map<number, Standing>();
  for (const m of [...lines].reverse()) {
    if (!m.mine || m.gone || m.files || m.news) continue;
    const s = stand(m.to, now);
    const well = m.to.some((d) =>
      ["read", "delivered", "noted"].includes(d.state),
    );
    if (well && said.has(s.text)) continue;
    if (well) said.add(s.text);
    stands.set(m.seq, s);
  }
  return (
    <ol className={touch ? "lines touch" : "lines"}>
      {lines.map((m, i) => {
        const last = lines[i - 1];
        const today = !last || day(last.at) !== day(m.at);
        const first =
          today ||
          !!m.quote ||
          fresh === m.seq ||
          !!last.news ||
          last.mine !== m.mine ||
          (!m.mine && last.author !== m.author) ||
          m.at - last.at > TOGETHER;
        return (
          <Fragment key={m.seq}>
            {today && (
              <li className="day">
                <Heading>{day(m.at)}</Heading>
              </li>
            )}
            {fresh === m.seq && (
              <li className="fresh">
                <span>New</span>
              </li>
            )}
            {m.news ? (
              <li data-seq={m.seq} tabIndex={-1} className="news">
                <strong>{name(m.mine ? "" : (m.author ?? ""))}</strong> {m.text}{" "}
                <time>{clock(m.at)}</time>
              </li>
            ) : (
              <li
                data-seq={m.seq}
                tabIndex={-1}
                className={[
                  "said",
                  first ? "first" : "",
                  !m.mine && calls(m.text, me) ? "called" : "",
                  m.mine ? "mine" : "",
                  m.seq === sought ? "sought" : "",
                  m.seq === more ? "open" : "",
                ]
                  .filter(Boolean)
                  .join(" ")}
              >
                <One
                  m={m}
                  first={first}
                  who={who}
                  name={name}
                  names={names}
                  follow={follow(m)}
                  stands={stands.get(m.seq)}
                  can={can}
                  open={open}
                  touch={touch}
                  editing={editing === m.seq}
                  edit={edit}
                  more={more === m.seq}
                  setMore={(on) => setMore(on ? m.seq : undefined)}
                >
                  {children(m)}
                </One>
              </li>
            )}
          </Fragment>
        );
      })}
    </ol>
  );
}

function One<M extends Line>({
  m,
  first,
  who,
  name,
  names,
  follow: followed,
  stands,
  can,
  open,
  touch,
  editing,
  edit,
  more,
  setMore,
  children,
}: {
  m: M;
  first: boolean;
  who: string;
  name: (device: string) => string;
  names?: string[];
  follow: string;
  stands?: Standing;
  can?: Can<M>;
  open?: (url: string) => void;
  touch: boolean;
  editing: boolean;
  edit(seq?: number): void;
  more: boolean;
  setMore(on: boolean): void;
  children: ReactNode;
}) {
  const [picking, setPicking] = useState<HTMLElement | null>(null),
    [asking, setAsking] = useState(false),
    [problem, setProblem] = useState("");
  // What opens under a message at the lower edge has to be seen.
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (more || asking || editing)
      // The message itself can be taller than what is shown of the talk.
      (
        body.current?.querySelector(".tools, .sure, .editing") ?? body.current
      )?.scrollIntoView({ block: "nearest" });
  }, [more, asking, editing]);
  const from = m.mine ? "You" : name(m.author ?? "");
  const change = async (what: Change) => {
    setProblem("");
    try {
      await can?.change(m, what);
      return true;
    } catch (e) {
      const text = String((e as Error)?.message ?? e).replace(/^Error: /, "");
      setProblem(/[.!?]$/.test(text) ? text : "That did not work. Try again.");
      return false;
    }
  };
  const has = (emoji: string) =>
    m.reactions.some((r) => r.emoji === emoji && r.by.includes(""));
  const react = (emoji: string) => {
    setPicking(null);
    if (touch) setMore(false);
    void change({ do: "react", emoji, on: !has(emoji) });
  };
  // One still being spoken can be answered once it is over.
  const live = m.mine && !!m.voice && !m.voice.whole;
  const usable = !!can && m.known && !m.gone && !live && !editing;
  const may = !can?.over;
  const follow = m.mine && (m.gone || m.edited) ? followed : "";
  const about = named(m);
  const done = (f: () => void) => () => {
    setMore(false);
    f();
  };
  const tools = usable && (
    <Tools
      about={about}
      touch={touch}
      items={[
        ...(may
          ? [
              ...QUICK.map((emoji) => ({
                label: `React with ${emoji}`,
                on: has(emoji),
                icon: <span className="sign">{emoji}</span>,
                run: () => react(emoji),
              })),
              {
                label: "Add a reaction",
                icon: <SmilePlus />,
                run: (at: HTMLElement) => setPicking(at),
              },
              {
                label: `Reply to: ${about}`,
                text: "Reply",
                icon: <CornerUpLeft />,
                main: true,
                run: done(() => can.reply(m)),
              },
            ]
          : []),
        m.text && {
          label: "Copy the words",
          text: "Copy",
          icon: <Copy />,
          run: done(
            () =>
              void can
                .copy(m.text)
                .catch(() => setProblem("Could not copy it. Try again.")),
          ),
        },
        may &&
          m.mine &&
          !m.voice && {
            label: "Edit",
            text: "Edit",
            icon: <Pencil />,
            run: done(() => edit(m.seq)),
          },
        may &&
          m.mine && {
            label: "Delete",
            text: "Delete",
            icon: <Trash2 />,
            run: done(() => setAsking(true)),
          },
      ].filter((t) => !!t)}
    />
  );
  return (
    <>
      {first ? (
        <Avatar name={m.mine ? "You" : from} />
      ) : (
        <time aria-hidden="true">{clock(m.at)}</time>
      )}
      <div className="body" ref={body}>
        {first && (
          <div className="from">
            <strong>{from}</strong>
            <small>{clock(m.at)}</small>
          </div>
        )}
        {m.quote && !m.gone && (
          <blockquote>
            <small>{m.quote.mine ? "You" : name(m.quote.author ?? "")}</small>
            <span>{m.quote.text}</span>
          </blockquote>
        )}
        {m.gone ? (
          <p className="gone">Message deleted</p>
        ) : (
          <>
            {children}
            {editing ? (
              <Edit
                text={m.text}
                least={m.files ? 0 : 1}
                cancel={() => edit()}
                save={async (text) => {
                  if (text === m.text || (await change({ do: "edit", text })))
                    edit();
                }}
              />
            ) : (
              m.text && <Rich text={m.text} open={open} names={names} />
            )}
            {m.edited && !editing && <small className="edited">Edited</small>}
          </>
        )}
        {!m.known && (
          <p>
            This was sent by a newer Bloop.{" "}
            {touch
              ? "Close and open Bloop to update."
              : "Update Bloop to see it."}
          </p>
        )}
        {m.reactions.length > 0 && (
          <div className="signs">
            {m.reactions.map((r) => {
              const by = list(r.by.map((d) => (d ? name(d) : "You")));
              return (
                <button
                  type="button"
                  key={r.emoji}
                  aria-pressed={r.by.includes("")}
                  aria-label={`${r.emoji} from ${by}`}
                  title={by}
                  disabled={!usable || !may}
                  onClick={() => react(r.emoji)}
                >
                  <span>
                    {r.emoji} <b>{r.by.length}</b>
                  </span>
                </button>
              );
            })}
          </div>
        )}
        {(stands && !live) || follow ? (
          <div className="stands">
            <small>{follow || stands!.text}</small>
            {!follow && stands?.again && can?.again && m.text && (
              <button type="button" onClick={() => can.again!(m)}>
                Send again
              </button>
            )}
          </div>
        ) : null}
        {asking && usable && (
          <div className="sure" role="group" aria-label="Delete this message?">
            <small>
              Delete it here and at {who}’s?
              {m.files ? " Files that were received stay." : ""}
            </small>
            <button
              type="button"
              className="danger"
              autoFocus
              onClick={() => {
                setAsking(false);
                void change({ do: "delete" });
              }}
            >
              Delete message
            </button>
            <button type="button" onClick={() => setAsking(false)}>
              Keep it
            </button>
          </div>
        )}
        {problem && (
          <small className="bad" role="alert">
            {problem}
          </small>
        )}
        {touch && more && tools}
      </div>
      {touch
        ? usable && (
            <button
              type="button"
              className="icon more"
              aria-label={`More for: ${about}`}
              aria-expanded={more}
              onClick={() => setMore(!more)}
            >
              <Ellipsis />
            </button>
          )
        : tools}
      {picking && (
        <EmojiPicker at={picking} pick={react} close={() => setPicking(null)} />
      )}
    </>
  );
}

type Tool = {
  label: string;
  /** Said beside the picture where there is room. */
  text?: string;
  icon: ReactNode;
  on?: boolean;
  /** The one the Tab key stops at. */
  main?: boolean;
  run(at: HTMLElement): void;
};
/** One stop for the Tab key; the arrows go through the rest. */
function Tools({
  about,
  touch,
  items,
}: {
  about: string;
  touch: boolean;
  items: Tool[];
}) {
  const box = useRef<HTMLDivElement>(null);
  return (
    <div
      className="tools"
      role="toolbar"
      aria-label={`What to do with: ${about}`}
      ref={box}
      onKeyDown={(e) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
        if (!step) return;
        const all = Array.from(box.current!.querySelectorAll("button"));
        const at = all.indexOf(document.activeElement as HTMLButtonElement);
        e.preventDefault();
        all[(at + step + all.length) % all.length]?.focus();
      }}
    >
      {items.map((t) => (
        <button
          type="button"
          key={t.label}
          className={touch && t.text ? "" : "icon"}
          tabIndex={touch || t.main ? 0 : -1}
          aria-label={t.label}
          aria-pressed={t.on}
          title={touch ? undefined : (t.text ?? t.label)}
          onClick={(e) => t.run(e.currentTarget)}
        >
          {t.icon}
          {touch && t.text}
        </button>
      ))}
    </div>
  );
}

function Edit({
  text: before,
  least,
  cancel,
  save,
}: {
  text: string;
  least: number;
  cancel(): void;
  save(text: string): Promise<void>;
}) {
  const [text, setText] = useState(before),
    [busy, setBusy] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const alive = useRef(true);
  useLayoutEffect(() => {
    box.current?.focus();
    box.current?.setSelectionRange(before.length, before.length);
  }, []);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);
  const n = chars(text.trim());
  const ready = !busy && n >= least && n <= TEXT_MAX;
  const go = async () => {
    if (!ready) return;
    setBusy(true);
    await save(text.trim());
    if (alive.current) setBusy(false);
  };
  return (
    <form
      className="editing"
      onSubmit={(e) => {
        e.preventDefault();
        void go();
      }}
    >
      <textarea
        ref={box}
        rows={1}
        aria-label="Edit message"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            cancel();
          } else if (
            e.key === "Enter" &&
            !e.shiftKey &&
            !e.nativeEvent.isComposing &&
            matchMedia("(hover: hover)").matches
          ) {
            e.preventDefault();
            void go();
          }
        }}
      />
      <div>
        <button type="button" onClick={cancel}>
          Cancel
        </button>
        <button className="primary" disabled={!ready}>
          Save
        </button>
      </div>
    </form>
  );
}
