// The messages with one device. A page of its own over the main one, with a way
// back. Nothing of it exists while messages are off.
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  AudioLines,
  ChevronLeft,
  Mic,
  Paperclip,
  Users,
  X,
} from "lucide-react";
import { ChatLines } from "../ui/chat-lines";
import { clock, day } from "../ui/format";
import { CAPTION_MAX, TEXT_MAX, chars } from "../ui/message-rules";
import { plain } from "../ui/rich";
import { VoicePlayer, length } from "../ui/voice-player";
import {
  callable,
  inGroup,
  list as sentence,
  members,
  myName,
} from "../ui/talks";
import type { GroupView } from "../ui/message-rules";
import { useAwake } from "./awake";
import type { Bloop } from "./bloop";
import { admitReadable, size } from "./flow";
import { KEPT_HERE, type Shown, type Spoken } from "./messages";
import { record, whyNot, type Recording } from "./recorder";
import type { Talk } from "./talk";

type Draft = { text: string; files: File[]; re?: Shown };
/** What was typed and not sent, by computer, for this visit. */
const drafts = new Map<string, Draft>();
const PAGE = 60;

const said = (m: Shown) =>
  (m.gone && "Message deleted") ||
  plain(m.text) ||
  m.files?.name ||
  (m.voice ? "Voice note" : "");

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
    <canvas
      className="picture"
      ref={canvas}
      hidden={!drawn}
      aria-hidden="true"
    />
  );
}

/** Who is in a group, and how to leave it. A computer made it, and only that
 *  one can add or remove somebody. */
function People({
  talk,
  g,
  known,
  over,
}: {
  talk: Talk;
  g: GroupView;
  known: Parameters<typeof members>[1];
  /** It was deleted here. */
  over(): void;
}) {
  const [sure, setSure] = useState(false),
    [problem, setProblem] = useState("");
  const act = (f: () => Promise<unknown>) =>
    void f().catch((e) => setProblem((e as Error).message));
  const all = members(g, known, undefined);
  return (
    <section className="panel people" aria-label={`People in ${g.name}`}>
      <ul>
        {all.map((m) => (
          <li key={m.devices[0]}>
            <span className="grow clip">{m.name}</span>
            <small>{m.left ? "Left" : m.maker ? "Made this group" : ""}</small>
          </li>
        ))}
      </ul>
      <small>
        End-to-end encrypted. Only the people in this group can read it. Only
        the computer that made it can add or remove people.
      </small>
      {!g.here ? (
        <button
          className="danger"
          onClick={() => act(() => talk.store.drop(g.key).then(over))}
        >
          Delete this chat here
        </button>
      ) : sure ? (
        <div className="line">
          <button
            className="danger"
            autoFocus
            onClick={() => act(() => talk.leave(g.key))}
          >
            Leave group
          </button>
          <button onClick={() => setSure(false)}>Stay</button>
        </div>
      ) : (
        <button onClick={() => setSure(true)}>Leave</button>
      )}
      {problem && (
        <small className="bad" role="alert">
          {problem}
        </small>
      )}
    </section>
  );
}

/** The voice room of a group. Nobody can call a phone, so it goes in through a
 *  computer that is inside. */
function Room({
  bloop,
  g,
  enter,
}: {
  bloop: Bloop;
  g: GroupView;
  enter(through: string): void;
}) {
  const near = bloop.devices.filter((d) =>
    g.people.some((p) => !p.left && p.devices.includes(d.id)),
  );
  const [inside, setInside] = useState<string>();
  const ids = near.map((d) => d.id).join();
  useEffect(() => {
    let live = true;
    const look = async () => {
      if (document.hidden) return;
      const found = await Promise.all(
        near.map((d) =>
          bloop
            .caller()
            .in_room(d.route, g.key)
            .then((yes) => (yes ? d.id : undefined))
            .catch(() => undefined),
        ),
      );
      if (live) setInside(found.find(Boolean));
    };
    void look();
    const again = setInterval(() => void look(), 10_000);
    return () => {
      live = false;
      clearInterval(again);
    };
  }, [ids, g.key]);
  const through = near.find((d) => d.id === inside);
  return (
    <section className="room" aria-label="Voice room">
      <AudioLines />
      <div className="grow">
        <strong>Voice room</strong>
        <small>
          {through
            ? `You go in through ${through.name}.`
            : "A phone goes in through a computer you know that is inside. None is right now."}
        </small>
      </div>
      {through && (
        <button className="primary" onClick={() => enter(through.id)}>
          Join
        </button>
      )}
    </section>
  );
}

export function Thread({
  bloop,
  talk,
  who: { id, name: who, group },
  back,
  above,
  files,
  pending,
  sendFiles,
  enter,
}: {
  bloop: Bloop;
  talk: Talk;
  /** A device, or a group by its key. */
  who: { id: string; name: string; group?: GroupView };
  back(): void;
  /** What needs an answer and belongs to no message. */
  above: ReactNode;
  /** The transfer of a message's files, as it stands on this phone. */
  files(m: Shown): ReactNode;
  /** Files on their way that the computer has not been offered yet. */
  pending: ReactNode;
  sendFiles(files: File[], text: string, re?: string): void;
  /** Goes into the voice room through that computer. Missing without calls. */
  enter?(through: string): void;
}) {
  const { store } = talk;
  const known = bloop.devices.map((d) => ({
    name: d.name,
    devices: [{ key: d.id }],
  }));
  const about = group && inGroup(group, known, undefined);
  const named = (device: string) =>
    about ? about.named(device) : device ? who : "You";
  /** Something can be written here. */
  const may = about?.allowed ?? true;
  const [people, setPeople] = useState(false);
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
  const [editing, setEditing] = useState<number>();
  // Where the new ones begin, as it was when the page was opened or came back.
  const [fresh, setFresh] = useState<number>();

  useEffect(() => title.current?.focus(), []);
  const first = useRef(true),
    came = useRef(false);
  useEffect(() => {
    const away = () => {
      if (document.hidden) came.current = true;
    };
    document.addEventListener("visibilitychange", away);
    return () => document.removeEventListener("visibilitychange", away);
  }, []);
  // Read means shown to someone.
  useEffect(() => {
    const look = () => {
      if (document.hidden) return;
      const n = store.unread(id);
      if (n && (first.current || !low.current || came.current))
        setFresh(all.filter((m) => !m.mine).at(-n)?.seq);
      if (n || all.length) first.current = came.current = false;
      void store.look(id);
    };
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
    const it = list.current?.querySelector<HTMLElement>(
      `[data-seq="${sought}"]`,
    );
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
    setFresh(undefined);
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
  async function take(more: File[]) {
    const got = await admitReadable(more);
    setChosen((now) => [...now, ...got.files]);
    if (more.length) setProblem(got.notice);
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
  useAwake(!!heard);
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
        {group && (
          <button
            className="icon"
            aria-label="People in this group"
            aria-expanded={people}
            onClick={() => setPeople(!people)}
          >
            <Users />
          </button>
        )}
      </div>
      <input
        type="search"
        aria-label={`Search messages with ${who}`}
        placeholder="Search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {people && group && (
        <People talk={talk} g={group} known={known} over={back} />
      )}
      {enter && group?.here && <Room bloop={bloop} g={group} enter={enter} />}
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
                {named(m.author)} · {day(m.at)}, {clock(m.at)}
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
          {!all.length && !group && (
            <p>
              Nothing here yet. What you write goes straight to {who},
              encrypted, and waits on this phone until both are open.
            </p>
          )}
          <ChatLines
            lines={messages}
            who={about?.others ?? who}
            name={named}
            names={callable(group)}
            me={myName(group)}
            stand={about?.stands}
            follow={about?.follows}
            fresh={fresh}
            sought={sought}
            touch
            heading="h2"
            editing={editing}
            edit={setEditing}
            can={{
              over: !may,
              change: (m, change) => talk.alter(id, m.seq, change),
              reply: (m) => {
                setRe(m);
                box.current?.focus();
              },
              again: (m) =>
                void attempt(() => talk.write(id, { text: m.text })),
              copy: (words) => navigator.clipboard.writeText(words),
            }}
          >
            {(m) =>
              m.gone ? null : (
                <>
                  {m.picture && <Picture load={() => store.preview(m.seq)} />}
                  {m.files && files(m)}
                  {m.voice && (
                    <VoicePlayer
                      voice={m.voice}
                      load={() => store.sound(id, m.mine, m.id, m.author)}
                    />
                  )}
                </>
              )
            }
          </ChatLines>
          {pending}
        </div>
      )}
      {sought !== undefined && !found && (
        <button className="quiet" onClick={newest}>
          Show newest
        </button>
      )}
      {store.isTyping(id) && (
        <small role="status">
          {sentence([...new Set(store.writers(id).map(named))])}{" "}
          {store.writers(id).length > 1 ? "are" : "is"} writing…
        </small>
      )}
      {!may && (
        <small role="status">
          {group?.here
            ? "Nobody else is in this group."
            : "You are no longer in this group."}
        </small>
      )}
      {may && (
        <div className="composer">
          {re && (
            <div className="line">
              <small className="grow clip">
                Reply to {re.mine ? "yourself" : named(re.author)}: {said(re)}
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
                    : group
                      ? "Goes to the group once you stop"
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
              {!group && (
                <label className="icon attach">
                  <Paperclip aria-hidden />
                  <input
                    type="file"
                    multiple
                    aria-label="Attach files"
                    onChange={(e) => {
                      const more = [...(e.target.files ?? [])];
                      e.target.value = "";
                      void take(more);
                    }}
                  />
                </label>
              )}
              <textarea
                ref={box}
                rows={1}
                readOnly={sending}
                aria-label={`Message to ${who}`}
                placeholder="Message"
                value={text}
                onChange={(e) => setText(e.target.value)}
                onPaste={(e) => {
                  const more = [...e.clipboardData.files];
                  if (!more.length || group) return;
                  e.preventDefault();
                  void take(more);
                }}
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
      )}
    </main>
  );
}
