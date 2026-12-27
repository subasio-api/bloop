// The messages with one person: read, search, answer, and send files. It is a
// dialog over the main screen, opened from that person's device, and nothing
// of it exists while messages are off.
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  CornerUpLeft,
  File,
  FolderOpen,
  Paperclip,
  Pause,
  Play,
  X,
} from "lucide-react";
import { cmd } from "./api";
import { IconButton } from "./controls";
import { basename, clock, day, timeLeft } from "./format";
import {
  CAPTION_MAX,
  TEXT_MAX,
  chars,
  linked,
  mention,
  movingText,
  overDetail,
  overText,
  standing,
  unknownText,
  type Message,
  type MessageFiles,
} from "./message-rules";
import { expiryText, heldExpiresAt } from "./people-rules";
import { plural, size, type Person } from "./people-view";
import { HeldCard, Preview, RequestCard } from "./request-cards";
import type { Model } from "./model";
import { VoicePlayer } from "./voice-player";

const PAGE = 50;
type Page = { messages: Message[]; more: boolean };
type Draft = { text: string; files: string[]; re?: Message };
/** What was typed and not sent, by person, until Bloop's window closes. */
const drafts = new Map<string, Draft>();

/** What was said in a voice note, as far as it is here. */
const sound = async (person: string, author: string, note: string) => {
  const { type, data } = await cmd<{ type: string; data: string }>(
    "message-voice",
    JSON.stringify({ person, author, note }),
  );
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type });
};
const toggled = (all: number[], k: number) =>
  all.includes(k) ? all.filter((x) => x !== k) : [...all, k];

export function MessageDialog({ app }: { app: Model }) {
  const person = app.snap?.people?.people.find((p) => p.id === app.talk);
  if (app.modal !== "Messages" || !app.snap?.messages || !person) return null;
  return <Thread key={person.id} app={app} person={person} />;
}

function Thread({ app, person }: { app: Model; person: Person }) {
  const { snap, report, fail, attach } = app;
  const who = person.name;
  const mail = snap!.messages!;
  const unread = mail.unread[person.id] ?? 0;
  const [page, setPage] = useState<Page>(),
    [limit, setLimit] = useState(PAGE),
    /** Showing the messages around this one instead of the newest. */
    [around, setAround] = useState<number>(),
    [query, setQuery] = useState(""),
    [found, setFound] = useState<Message[]>();
  const list = useRef<HTMLDivElement>(null),
    box = useRef<HTMLTextAreaElement>(null);
  const typed = query.trim();

  // Closed as a dialog, not just taken away, so the keyboard is back at the
  // button that opened it.
  useLayoutEffect(() => {
    const dialog = list.current?.closest("dialog");
    return () => dialog?.close();
  }, []);

  // Asked again whenever something changed. A late answer to an earlier
  // question never replaces a newer one.
  useEffect(() => {
    let current = true;
    cmd<Page>("messages", JSON.stringify({ person: person.id, limit, around }))
      .then((p) => current && setPage(p))
      .catch((e) => current && report(e));
    return () => {
      current = false;
    };
  }, [person.id, limit, around, mail.changes]);
  useEffect(() => {
    if (!typed) return setFound(undefined);
    let current = true;
    cmd<Page>("messages", JSON.stringify({ person: person.id, find: typed }))
      .then((p) => current && setFound(p.messages))
      .catch((e) => current && report(e));
    return () => {
      current = false;
    };
  }, [person.id, typed, mail.changes]);

  // Stay at the newest message, or keep the one being read where it is when
  // others come or go around it.
  const place = useRef<{
    low: boolean;
    /** Bring the message that was asked for into view once it is here. */
    seek: boolean;
    top?: { seq: string; at: number };
  }>({ low: true, seek: false });
  const messages = page?.messages;
  const last = messages?.at(-1)?.seq ?? 0;
  const settle = useCallback(() => {
    const el = list.current;
    if (el && place.current.low) el.scrollTop = el.scrollHeight;
  }, []);
  const offset = (el: Element, it: Element) =>
    // The lower edge: a day's heading above a message comes and goes.
    it.getBoundingClientRect().bottom - el.getBoundingClientRect().top;
  const scrolled = () => {
    const el = list.current;
    if (!el) return;
    place.current.low = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
    const it = Array.from(el.querySelectorAll<HTMLElement>("[data-seq]")).find(
      (li) => offset(el, li) > 0,
    );
    place.current.top = it && { seq: it.dataset.seq!, at: offset(el, it) };
  };
  useLayoutEffect(() => {
    const el = list.current;
    if (!el || !messages) return;
    const { seek, low, top } = place.current;
    const item = (seq: string | number) =>
      el.querySelector<HTMLElement>(`[data-seq="${seq}"]`);
    if (seek) {
      const it = item(around!);
      place.current.seek = false;
      it?.scrollIntoView({ block: "center" });
      it?.focus({ preventScroll: true });
    } else if (low) return settle();
    else if (top) {
      const it = item(top.seq);
      if (it) el.scrollTop += offset(el, it) - top.at;
    }
  }, [messages, found]);
  // A row that grew, such as one that shows progress now.
  useLayoutEffect(settle, [snap]);

  // Read means shown to someone: the window is in front, and the newest
  // message is in view.
  const told = useRef(0);
  const look = useCallback(() => {
    if (!unread || !last || told.current >= last || typed) return;
    if (document.hidden || !document.hasFocus() || !place.current.low) return;
    told.current = last;
    cmd("message-read", JSON.stringify({ person: person.id, seq: last }))
      .then(app.refresh)
      .catch(() => {
        told.current = 0;
      });
  }, [unread, last, typed, person.id]);
  useEffect(() => {
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [look]);

  const saved = drafts.get(person.id);
  const [text, setText] = useState(saved?.text ?? ""),
    [files, setFiles] = useState<string[]>(saved?.files ?? []),
    [re, setRe] = useState<Message | undefined>(saved?.re),
    [sending, setSending] = useState(false);
  useEffect(() => {
    drafts.set(person.id, { text, files, re });
  }, [person.id, text, files, re]);
  const add = (paths: string[]) =>
    setFiles((now) => [...new Set([...now, ...paths])]);
  // Files dropped on the window go here while it is open.
  useEffect(() => {
    attach.current = add;
    return () => {
      attach.current = undefined;
    };
  }, []);

  const allowed = !!person.effective.message;
  const most = files.length ? CAPTION_MAX : TEXT_MAX;
  const long = chars(text.trim()) > most;
  const ready =
    allowed && !sending && !long && (!!text.trim() || !!files.length);
  const newest = () => {
    place.current = { low: true, seek: false };
    setAround(undefined);
    setLimit(PAGE);
  };
  async function deliver(what: string, answers?: string, paths: string[] = []) {
    fail("");
    setSending(true);
    try {
      await cmd(
        "message-send",
        JSON.stringify({ person: person.id, text: what, re: answers }),
        paths,
      );
      newest();
      await app.refresh();
      return true;
    } catch (e) {
      if (!String(e).includes("Preparing canceled")) report(e);
      return false;
    } finally {
      setSending(false);
    }
  }
  async function send() {
    if (!ready) return;
    if (await deliver(text, re?.id, files)) {
      setText("");
      setFiles([]);
      setRe(undefined);
    }
    box.current?.focus();
  }
  const writing = useRef(0);
  const edit = (next: string) => {
    setText(next);
    // The core checks the choice as well, and says nothing without it.
    if (!person.typing || !next.trim()) return;
    if (Date.now() - writing.current < 3000) return;
    writing.current = Date.now();
    cmd("message-typing", JSON.stringify({ person: person.id })).catch(
      () => {},
    );
  };
  const answer = (m: Message) => {
    setRe(m);
    box.current?.focus();
  };

  return (
    <div className="messages">
      <input
        type="search"
        className="wide"
        aria-label={`Search messages with ${who}`}
        placeholder="Search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape" && query) {
            // Leaves the search, not the messages.
            e.preventDefault();
            setQuery("");
          }
        }}
      />
      {found ? (
        <section className="found" aria-label="Search results">
          <small role="status">
            {found.length ? plural(found.length, "message") : "Nothing found."}
          </small>
          <ol>
            {found.map((m) => (
              <li key={m.seq}>
                <button
                  onClick={() => {
                    place.current = { low: false, seek: true };
                    setPage(undefined);
                    setLimit(PAGE);
                    setAround(m.seq);
                    setQuery("");
                  }}
                >
                  <small>
                    {m.mine ? "You" : who} · {day(m.at)}, {clock(m.at)}
                  </small>
                  <span>{mention(m)}</span>
                </button>
              </li>
            ))}
          </ol>
        </section>
      ) : (
        <div
          className="log"
          role="log"
          aria-label={`Messages with ${who}`}
          tabIndex={0}
          ref={list}
          onScroll={() => {
            scrolled();
            look();
          }}
        >
          {page?.more && (
            <button
              className="plain"
              onClick={() => {
                place.current.low = false;
                setLimit((n) => Math.min(n + PAGE, 500));
              }}
            >
              Earlier messages
            </button>
          )}
          {messages && !messages.length && (
            <p>
              Nothing here yet. What you write goes straight to {who}’s devices,
              encrypted, and waits here while they are off.
            </p>
          )}
          <ol>
            {messages?.map((m, i) => (
              <li
                key={m.seq}
                data-seq={m.seq}
                tabIndex={-1}
                className={[
                  m.mine ? "mine" : "",
                  m.seq === around ? "sought" : "",
                ]
                  .join(" ")
                  .trim()}
              >
                {(!i || day(messages[i - 1].at) !== day(m.at)) && (
                  <h3>{day(m.at)}</h3>
                )}
                <Bubble
                  m={m}
                  who={who}
                  app={app}
                  person={person}
                  answer={allowed ? answer : undefined}
                  again={
                    allowed && !sending ? () => void deliver(m.text) : undefined
                  }
                  loaded={settle}
                />
              </li>
            ))}
          </ol>
        </div>
      )}
      {around !== undefined && !found && (
        <button
          className="plain"
          onClick={() => {
            newest();
            box.current?.focus();
          }}
        >
          Show newest
        </button>
      )}
      <small className="writing" role="status">
        {mail.typing.includes(person.id) ? `${who} is writing…` : ""}
      </small>
      {allowed ? (
        <div className="composer">
          {re && (
            <div className="line answering">
              <small className="clip">
                Reply to {re.mine ? "yourself" : who}:{" "}
                {mention(re)}
              </small>
              <IconButton
                label="Don’t reply"
                onClick={() => {
                  setRe(undefined);
                  box.current?.focus();
                }}
              >
                <X />
              </IconButton>
            </div>
          )}
          {files.length > 0 && (
            <ul aria-label="Files to send">
              {files.map((f) => (
                <li key={f}>
                  <span className="clip" title={f}>
                    {basename(f)}
                  </span>
                  <IconButton
                    label={`Remove ${basename(f)}`}
                    onClick={() =>
                      setFiles((all) => all.filter((x) => x !== f))
                    }
                  >
                    <X />
                  </IconButton>
                </li>
              ))}
            </ul>
          )}
          {sending && files.length > 0 && (
            <div className="line">
              <div className="grow">
                <small role="status">Preparing files…</small>
                <progress
                  aria-label="Preparing files"
                  value={snap?.preparing?.done ?? 0}
                  max={snap?.preparing?.total || 1}
                />
              </div>
              <IconButton
                label="Stop preparing"
                onClick={() => app.act("cancel-prepare")}
              >
                <X />
              </IconButton>
            </div>
          )}
          <form
            className="compose"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
            <button
              type="button"
              className="icon"
              title="Attach files"
              aria-label="Attach files"
              onClick={() =>
                cmd<string[]>("pick", "files")
                  .then(add)
                  .catch((e) => report(e))
              }
            >
              <Paperclip />
            </button>
            <textarea
              // The dialog puts the cursor here when it opens.
              ref={(el) => {
                box.current = el;
                el?.setAttribute("autofocus", "");
              }}
              rows={1}
              // What is being sent stays as it is until it went or did not.
              readOnly={sending}
              aria-label={`Message to ${who}`}
              placeholder="Message"
              value={text}
              onChange={(e) => edit(e.target.value)}
              onKeyDown={(e) => {
                if (
                  e.key === "Enter" &&
                  !e.shiftKey &&
                  !e.nativeEvent.isComposing
                ) {
                  e.preventDefault();
                  void send();
                }
              }}
            />
            <button className="primary" disabled={!ready}>
              {sending ? "Sending" : "Send"}
            </button>
          </form>
          {long && (
            <small className="caution" role="alert">
              Keep it under {most.toLocaleString()} characters.
            </small>
          )}
        </div>
      ) : (
        <div className="line">
          <small>Messages are off for {who}.</small>
          <button onClick={() => app.open("Devices")}>Manage devices</button>
        </div>
      )}
    </div>
  );
}

function Bubble({
  m,
  who,
  app,
  person,
  answer,
  again,
  loaded,
}: {
  m: Message;
  who: string;
  app: Model;
  person: Person;
  answer?: (m: Message) => void;
  again?: () => void;
  loaded: () => void;
}) {
  const stands = m.mine ? standing(m.to, who, Date.now()) : undefined;
  return (
    <>
      <div className="bubble">
        <small>
          {m.mine ? "You" : who} · {clock(m.at)}
        </small>
        {m.quote && (
          <blockquote>
            <small>{m.quote.mine ? "You" : who}</small>
            <span>{m.quote.text}</span>
          </blockquote>
        )}
        {m.files && (
          <Attached
            m={m}
            f={m.files}
            who={who}
            app={app}
            person={person}
            loaded={loaded}
          />
        )}
        {m.voice && (
          <VoicePlayer
            voice={m.voice}
            load={() => sound(person.id, m.author, m.id)}
          />
        )}
        {m.text && <p className="message">{m.text}</p>}
        {!m.known && (
          <p>This was sent by a newer Bloop. Update Bloop to see it.</p>
        )}
        {/* Files say themselves how far they are. */}
        {stands && !m.files && (
          <div className="stands">
            <small>{stands.text}</small>
            {stands.again && again && (
              <button type="button" onClick={again}>
                Send again
              </button>
            )}
          </div>
        )}
      </div>
      {answer && m.known && (
        <IconButton
          label={`Reply to: ${mention(m).slice(0, 60)}`}
          onClick={() => answer(m)}
        >
          <CornerUpLeft />
        </IconButton>
      )}
    </>
  );
}

/** The files of a message, with everything that can be done with them now. */
function Attached({
  m,
  f,
  who,
  app,
  person,
  loaded,
}: {
  m: Message;
  f: MessageFiles;
  who: string;
  app: Model;
  person: Person;
  loaded: () => void;
}) {
  const { snap, act, retryable } = app;
  const [off, setOff] = useState<number[]>([]);
  const toggle = (k: number) => setOff((now) => toggled(now, k));
  const now = linked(
    m,
    f,
    snap?.jobs ?? [],
    snap?.held ?? [],
    snap?.history ?? [],
  );
  const picture = f.preview && (
    <div className="picture" onLoadCapture={loaded}>
      <Preview t={f.preview} />
    </div>
  );
  const row = (line: string, buttons?: React.ReactNode, more?: string) => (
    <>
      <div className="attached">
        <File />
        <div className="grow">
          <strong className="clip" title={f.name}>
            {f.name}
          </strong>
          <small>
            {f.count > 1 && `${plural(f.count, "file")} · `}
            <code>{size(f.total)}</code>
          </small>
        </div>
        {buttons}
      </div>
      <small role="status">{line}</small>
      {more && <small className="connection-hint">{more}</small>}
    </>
  );
  // The same card as on the main screen, so a yes means the same here.
  if (now.is === "request")
    return (
      <>
        {picture}
        <RequestCard
          job={{ ...now.job, message: "" }}
          who={who}
          canBlock={false}
          off={off}
          toggle={toggle}
          act={act}
        />
      </>
    );
  if (now.is === "held") {
    const h = now.held;
    return (
      <>
        {picture}
        <HeldCard
          held={{ ...h, message: "" }}
          who={who}
          when={`${day(h.heldAt)}, ${clock(h.heldAt)}`}
          expires={expiryText(
            heldExpiresAt(h.heldAt, h.expiryHint, person.hold_expiry_ms),
            Date.now(),
          )}
          off={off}
          toggle={toggle}
          act={act}
        />
      </>
    );
  }
  if (now.is === "moving") {
    const j = now.job;
    const active = ["Transferring", "Paused"].includes(j.state);
    const moving =
      j.state === "Transferring" && j.speed > 0 && j.done < j.total;
    return (
      <>
        {picture}
        {row(
          movingText(j, who),
          <>
            {active &&
              (j.state === "Paused" ? (
                <IconButton
                  label={`Resume ${f.name}`}
                  onClick={() => act("resume", j.id)}
                >
                  <Play />
                </IconButton>
              ) : (
                <IconButton
                  label={`Pause ${f.name}`}
                  onClick={() => act("pause", j.id)}
                >
                  <Pause />
                </IconButton>
              ))}
            <IconButton
              label={`Cancel ${f.name}`}
              onClick={() => act("cancel", j.id)}
            >
              <X />
            </IconButton>
          </>,
        )}
        {active && (
          <>
            <progress
              aria-label={`Progress of ${f.name}`}
              value={j.done}
              max={j.total || 1}
            />
            <small>
              <code>
                {size(j.done)} / {size(j.total)}
              </code>
              {moving &&
                ` · ${j.speed.toFixed(1)} MB/s · ${timeLeft((j.total - j.done) / 1e6 / j.speed)}`}
            </small>
          </>
        )}
      </>
    );
  }
  if (now.is === "over") {
    const j = now.job;
    const bad = j.state === "Failed";
    // A changed file needs a new selection; the old one cannot work.
    const retry =
      j.state !== "Complete" &&
      retryable.has(j.id) &&
      !j.error.includes("Select it again");
    return (
      <>
        {picture}
        {row(
          overText(j, who),
          <>
            {retry && <button onClick={() => act("retry", j.id)}>Retry</button>}
            {j.path && j.state === "Complete" && (
              <button onClick={() => act("reveal", String(j.at))}>
                <FolderOpen /> Show in folder
              </button>
            )}
          </>,
          bad ? overDetail(j) : undefined,
        )}
      </>
    );
  }
  return (
    <>
      {picture}
      {row(
        now.is === "elsewhere"
          ? "Sent to another of your devices"
          : m.mine
            ? unknownText(m.to, who, Date.now())
            : "Not here yet, or cleared from your history",
      )}
    </>
  );
}
