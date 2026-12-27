// The messages with one computer, and the switches for them. A page of its own
// over the main one, with a way back. Nothing of it exists while messages are off.
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ChevronLeft, CornerUpLeft, Mic, Paperclip, X } from "lucide-react";
import { clock, day } from "../ui/format";
import { CAPTION_MAX, TEXT_MAX, chars, standing } from "../ui/message-rules";
import { VoicePlayer, length } from "../ui/voice-player";
import type { Bloop, Device } from "./bloop";
import { admitReadable, size } from "./flow";
import { KEPT_HERE, type Shown, type Spoken } from "./messages";
import { record, whyNot, type Recording } from "./recorder";
import type { Talk } from "./talk";

type Draft = { text: string; files: File[]; re?: Shown };
/** What was typed and not sent, by computer, for this visit. */
const drafts = new Map<string, Draft>();
const PAGE = 60;

const said = (m: Shown) =>
  m.text || m.files?.name || (m.voice ? "Voice note" : "");

/** A preview, drawn onto a canvas so that no image address is ever made. */
function Picture({ load }: { load(): Promise<Uint8Array | undefined> }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [drawn, setDrawn] = useState(false);
  useEffect(() => {
    let live = true;
    void (async () => {
      const bytes = await load();
      const c = canvas.current;
      if (!bytes || !c || !live) return;
      const image = await createImageBitmap(new Blob([bytes as BlobPart]));
      if (live) {
        [c.width, c.height] = [image.width, image.height];
        c.getContext("2d")?.drawImage(image, 0, 0);
        setDrawn(true);
      }
      image.close();
    })().catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  return (
    <canvas className="picture" ref={canvas} hidden={!drawn} aria-hidden="true" />
  );
}

export function Thread({
  bloop,
  talk,
  device,
  back,
  above,
  files,
  pending,
  sendFiles,
}: {
  bloop: Bloop;
  talk: Talk;
  device: Device;
  back(): void;
  /** What needs an answer and belongs to no message. */
  above: ReactNode;
  /** The transfer of a message's files, as it stands on this phone. */
  files(m: Shown): ReactNode;
  /** Files on their way that the computer has not been offered yet. */
  pending: ReactNode;
  sendFiles(files: File[], text: string, re?: string): void;
}) {
  const { id, name: who } = device;
  const { store } = talk;
  const [limit, setLimit] = useState(PAGE),
    [query, setQuery] = useState(""),
    [sought, setSought] = useState<number>();
  const list = useRef<HTMLDivElement>(null),
    box = useRef<HTMLTextAreaElement>(null),
    title = useRef<HTMLHeadingElement>(null);
  const all = store.list(id);
  const from = sought === undefined ? all.length - limit : 0;
  const messages = from > 0 ? all.slice(from) : all;
  const typed = query.trim();
  const found = typed ? store.search(id, typed) : undefined;
  const low = useRef(true);

  useEffect(() => title.current?.focus(), []);
  // Read means shown to someone.
  useEffect(() => {
    const look = () => void (!document.hidden && store.look(id));
    look();
    document.addEventListener("visibilitychange", look);
    return () => document.removeEventListener("visibilitychange", look);
  }, [store.changes, id]);
  // Stay at the newest message, unless somebody reads further up.
  useLayoutEffect(() => {
    const el = list.current;
    if (el && low.current) el.scrollTop = el.scrollHeight;
  });
  useLayoutEffect(() => {
    if (sought === undefined || found) return;
    const it = list.current?.querySelector<HTMLElement>(`[data-seq="${sought}"]`);
    it?.scrollIntoView({ block: "center" });
    it?.focus({ preventScroll: true });
  }, [sought, !found]);

  const draft = drafts.get(id);
  const [text, setText] = useState(draft?.text ?? ""),
    [chosen, setChosen] = useState<File[]>(draft?.files ?? []),
    [re, setRe] = useState<Shown | undefined>(draft?.re),
    [problem, setProblem] = useState(""),
    [sending, setSending] = useState(false);
  useEffect(() => {
    drafts.set(id, { text, files: chosen, re });
  }, [id, text, chosen, re]);
  const most = chosen.length ? CAPTION_MAX : TEXT_MAX;
  const long = chars(text.trim()) > most;
  const ready = !sending && !long && (!!text.trim() || chosen.length > 0);
  const newest = () => {
    low.current = true;
    setSought(undefined);
    setLimit(PAGE);
  };
  async function attempt(f: () => Promise<unknown>) {
    setProblem("");
    setSending(true);
    try {
      await f();
      newest();
      return true;
    } catch (e) {
      setProblem(
        (e as Error)?.message?.endsWith(".")
          ? (e as Error).message
          : "This phone could not keep it. Free some space and try again.",
      );
      return false;
    } finally {
      setSending(false);
    }
  }
  async function send() {
    if (!ready) return;
    const ok = await attempt(async () =>
      chosen.length
        ? sendFiles(chosen, text.trim(), re?.id)
        : talk.write(id, { text, re: re?.id }),
    );
    if (ok) {
      setText("");
      setChosen([]);
      setRe(undefined);
    }
    box.current?.focus();
  }
  const spoken = useRef<{ note: Spoken; mic: Recording }>(undefined);
  const gone = useRef(false);
  const [heard, setHeard] = useState<{ ms: number; live: boolean }>();
  async function speak() {
    setProblem("");
    setSending(true);
    let note: Spoken | undefined;
    try {
      note = talk.speak(id, bloop.there(id), re?.id);
      const saying = note;
      let ms = 0;
      let left = false;
      const mic = await record({
        piece: async (bytes, at) => {
          if (left) return;
          ms = at;
          setHeard((h) => h && { ...h, ms });
          await saying.add(bytes, at);
        },
        ended: () => void hush(true),
      });
      if (gone.current) {
        // Allowed only after the page was left: nobody meant to speak now.
        left = true;
        await mic.stop();
        await note.end(0);
        return;
      }
      spoken.current = { note, mic };
      setHeard({ ms, live: note.live });
    } catch (e) {
      await note?.end(0).catch(() => {});
      setProblem(
        (e as Error)?.message?.startsWith("Too many")
          ? (e as Error).message
          : whyNot(e),
      );
    } finally {
      setSending(false);
    }
  }
  const last = useRef(0);
  last.current = heard?.ms ?? last.current;
  async function hush(keep: boolean) {
    const s = spoken.current;
    if (!s) return;
    spoken.current = undefined;
    const ok = await attempt(async () => {
      try {
        await s.mic.stop();
      } finally {
        if (!keep) s.note.discard();
        await s.note.end(last.current);
      }
    });
    setHeard(undefined);
    if (ok && keep) setRe(undefined);
  }
  // Leaving the page ends the note; what was said is sent.
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      void hush(true);
    };
  }, []);

  return (
    <main className="talk">
      <div className="line">
        <button className="icon" aria-label="Back" onClick={back}>
          <ChevronLeft />
        </button>
        <h1 className="grow clip" tabIndex={-1} ref={title}>
          {who}
        </h1>
      </div>
      <input
        type="search"
        aria-label={`Search messages with ${who}`}
        placeholder="Search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {above}
      {found ? (
        <section className="log" aria-label="Search results">
          <small role="status">
            {!found.length
              ? "Nothing found."
              : found.length === 1
                ? "1 message"
                : `${found.length} messages`}
          </small>
          {found.map((m) => (
            <button
              key={m.seq}
              className="hit"
              onClick={() => {
                low.current = false;
                setSought(m.seq);
                setQuery("");
              }}
            >
              <small>
                {m.mine ? "You" : who} · {day(m.at)}, {clock(m.at)}
              </small>
              <span>{said(m)}</span>
            </button>
          ))}
        </section>
      ) : (
        <div
          className="log"
          role="log"
          aria-label={`Messages with ${who}`}
          tabIndex={0}
          ref={list}
          onScroll={(e) => {
            const el = e.currentTarget;
            low.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
          }}
        >
          {from > 0 ? (
            <button
              className="quiet"
              onClick={() => {
                low.current = false;
                setLimit(limit + PAGE);
              }}
            >
              Earlier messages
            </button>
          ) : (
            <small className="kept">{KEPT_HERE}</small>
          )}
          {!all.length && (
            <p>
              Nothing here yet. What you write goes straight to {who},
              encrypted, and waits on this phone until both are open.
            </p>
          )}
          <ol>
            {messages.map((m, i) => (
              <li
                key={m.seq}
                data-seq={m.seq}
                tabIndex={-1}
                className={m.mine ? "mine" : ""}
              >
                {(!i || day(messages[i - 1].at) !== day(m.at)) && (
                  <h2>{day(m.at)}</h2>
                )}
                <Bubble
                  m={m}
                  who={who}
                  talk={talk}
                  device={id}
                  files={files}
                  answer={() => {
                    setRe(m);
                    box.current?.focus();
                  }}
                  again={
                    m.text && !sending
                      ? () => void attempt(() => talk.write(id, { text: m.text }))
                      : undefined
                  }
                />
              </li>
            ))}
          </ol>
          {pending}
        </div>
      )}
      {sought !== undefined && !found && (
        <button className="quiet" onClick={newest}>
          Show newest
        </button>
      )}
      {store.isTyping(id) && <small role="status">{who} is writing…</small>}
      <div className="composer">
        {re && (
          <div className="line">
            <small className="grow clip">
              Reply to {re.mine ? "yourself" : who}: {said(re)}
            </small>
            <button
              className="icon"
              aria-label="Don’t reply"
              onClick={() => setRe(undefined)}
            >
              <X />
            </button>
          </div>
        )}
        {chosen.length > 0 && (
          <ul aria-label="Files to send">
            {chosen.map((f, i) => (
              <li key={i}>
                <span className="clip">{f.name}</span>
                <small>{size(f.size)}</small>
                <button
                  className="icon"
                  aria-label={`Leave out ${f.name}`}
                  onClick={() => setChosen(chosen.filter((x) => x !== f))}
                >
                  <X />
                </button>
              </li>
            ))}
          </ul>
        )}
        {heard ? (
          <div className="speaking" role="group" aria-label="Voice note">
            <span className="grow">
              <strong>
                Recording <code>{length(heard.ms)}</code>
              </strong>
              <small>
                {heard.live
                  ? `Goes to ${who} as you speak`
                  : `Waits for ${who} once you stop`}
              </small>
            </span>
            {!heard.live && (
              <button onClick={() => void hush(false)}>Delete</button>
            )}
            <button
              className="primary"
              autoFocus
              onClick={() => void hush(true)}
            >
              {heard.live ? "Stop" : "Stop and send"}
            </button>
          </div>
        ) : (
          <form
            className="compose"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
            <label className="icon attach">
              <Paperclip aria-hidden />
              <input
                type="file"
                multiple
                aria-label="Attach files"
                onChange={async (e) => {
                  const more = [...(e.target.files ?? [])];
                  e.target.value = "";
                  const got = await admitReadable(more);
                  setChosen((now) => [...now, ...got.files]);
                  if (more.length) setProblem(got.notice);
                }}
              />
            </label>
            <textarea
              ref={box}
              rows={1}
              readOnly={sending}
              aria-label={`Message to ${who}`}
              placeholder="Message"
              value={text}
              onChange={(e) => setText(e.target.value)}
            />
            {text.trim() || chosen.length ? (
              <button className="primary" disabled={!ready}>
                Send
              </button>
            ) : (
              <button
                type="button"
                className="icon"
                aria-label="Record a voice note"
                disabled={sending}
                onClick={() => void speak()}
              >
                <Mic />
              </button>
            )}
          </form>
        )}
        {(problem || long) && (
          <small className="bad" role="alert">
            {long
              ? `Keep it under ${most.toLocaleString()} characters.`
              : problem}
          </small>
        )}
      </div>
    </main>
  );
}

function Bubble({
  m,
  who,
  talk,
  device,
  files,
  answer,
  again,
}: {
  m: Shown;
  who: string;
  talk: Talk;
  device: string;
  files(m: Shown): ReactNode;
  answer(): void;
  again?: () => void;
}) {
  const live = m.mine && m.voice && !m.voice.whole;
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
        {m.picture && <Picture load={() => talk.store.preview(m.seq)} />}
        {m.files && files(m)}
        {m.voice && (
          <VoicePlayer
            voice={m.voice}
            load={() => talk.store.sound(device, m.mine, m.id)}
          />
        )}
        {m.text && <p className="said">{m.text}</p>}
        {!m.known && (
          <p>This was sent by a newer Bloop. Close and open Bloop to update.</p>
        )}
        {/* Files say themselves how far they are. */}
        {stands && !m.files && !live && (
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
      {m.known && !live && (
        <button
          className="icon"
          aria-label={`Reply to: ${said(m).slice(0, 60)}`}
          onClick={answer}
        >
          <CornerUpLeft />
        </button>
      )}
    </>
  );
}

/** The switch, folded away at the end of the page like the relay. Off, it is
    one line of text; what belongs to it shows once it is on. */
export function MessageSettings({ bloop }: { bloop: Bloop }) {
  const [busy, setBusy] = useState(false),
    [problem, setProblem] = useState("");
  const { talk, devices } = bloop;
  const chosen = bloop.messageChoice().with;
  const lost = !talk && bloop.messageChoice().on;
  async function change(f: () => Promise<void>) {
    setBusy(true);
    setProblem("");
    try {
      await f();
    } catch (e) {
      setProblem((e as Error)?.message || "That didn’t work. Try again.");
    } finally {
      setBusy(false);
    }
  }
  const nameOf = (id: string) => devices.find((d) => d.id === id)?.name ?? "";
  return (
    <details className="settings" data-message-settings>
      <summary>Bloop Message{talk ? " · On" : ""}</summary>
      <div className="panel">
        <label className="switch">
          <span className="grow">Bloop Message</span>
          <input
            type="checkbox"
            role="switch"
            checked={!!talk}
            disabled={busy}
            onChange={(e) => {
              const on = e.target.checked;
              void change(() => bloop.setMessage(on));
            }}
          />
        </label>
        <small>
          Write to trusted friends’ computers, encrypted all the way. While it
          is off, none of it runs.
        </small>
        {lost && !problem && (
          <small className="bad" role="status">
            Messages could not be opened. Close Bloop and open it again.
          </small>
        )}
        {talk && (
          <>
            <small>{KEPT_HERE}</small>
            <fieldset>
              <legend>Allow messages with</legend>
              {devices.map((d) => (
                <label className="switch" key={d.id}>
                  <span className="grow clip">{d.name}</span>
                  <input
                    type="checkbox"
                    checked={chosen.includes(d.id)}
                    onChange={(e) => bloop.setFriend(d.id, e.target.checked)}
                  />
                </label>
              ))}
              <small>
                The computer has to allow messages from this phone too: there,
                make this phone a trusted friend.
              </small>
            </fieldset>
            <label className="switch">
              <span className="grow">Show when a message waits</span>
              <input
                type="checkbox"
                role="switch"
                checked={talk.alerts.on}
                disabled={busy}
                onChange={(e) => {
                  const on = e.target.checked;
                  void change(() =>
                    on ? talk.alerts.turnOn() : talk.alerts.turnOff(),
                  );
                }}
              />
            </label>
            <small>
              While Bloop is closed, a computer can ask your phone’s
              notification service to show that something waits. It never says
              who or what.
            </small>
            {talk.alerts.refused().map((id) => (
              <small key={id} role="status">
                {nameOf(id)} doesn’t do this. It has to be turned on there, in
                Settings.
              </small>
            ))}
          </>
        )}
        {problem && (
          <small className="bad" role="alert">
            {problem}
          </small>
        )}
      </div>
    </details>
  );
}
