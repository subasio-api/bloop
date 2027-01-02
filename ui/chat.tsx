// Messages on the computer: everybody there is on the left, what was said in
// the middle, and who is there on the right. Nothing of it exists while
// messages are off.
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  AudioLines,
  Bell,
  BellOff,
  Monitor,
  Paperclip,
  Phone,
  Search,
  SendHorizontal,
  SquarePen,
  Smartphone,
  Smile,
  Users,
  X,
} from "lucide-react";
import { cmd } from "./api";
import { turnIn, voicesIn } from "./call";
import { callable, talks as busyWith } from "./call-view";
import { Avatar, ChatLines } from "./chat-lines";
import { Attached } from "./chat-files";
import { IconButton } from "./controls";
import { EmojiPicker } from "./emoji";
import { basename, clock, day, explain } from "./format";
import {
  CAPTION_MAX,
  TEXT_MAX,
  chars,
  mention,
  type Message,
} from "./message-rules";
import { GroupPanel } from "./group-view";
import { mute } from "./people-rules";
import { plural, type Person } from "./people-view";
import {
  calling,
  callable as names,
  list as sentence,
  myName,
  talks,
  type Talk,
} from "./talks";
import { reachable } from "./reach-view";
import type { Model } from "./model";
import { VoicePlayer } from "./voice-player";
import { RoomRow } from "./voice-room";
import "./chat.css";

const PAGE = 50;
/** As many as one answer of the core carries. */
const MOST = 2000;
type Page = { messages: Message[]; more: boolean };
type Latest = Message & { person: string };
type Draft = { text: string; files: string[]; re?: Message };
/** What was typed and not sent, by person, until Bloop's window closes. */
const drafts = new Map<string, Draft>();
/** One that was just written: shown at once, before the core has kept it. */
type Going = Draft & { key: number; at: number; id?: string };
let keys = 0;

/** What was said in a voice note, as far as it is here. */
const sound = async (person: string, author: string, note: string) => {
  const { type, data } = await cmd<{ type: string; data: string }>(
    "message-voice",
    JSON.stringify({ person, author, note }),
  );
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type });
};
/** A short time for a list: the hour today, otherwise the day. */
const when = (at: number) =>
  day(at) === "Today"
    ? clock(at)
    : day(at) === "Yesterday"
      ? "Yesterday"
      : new Date(at).toLocaleDateString(undefined, {
          day: "numeric",
          month: "short",
        });
export function Chat({ app }: { app: Model }) {
  const { snap, talk, openMessages } = app;
  const mail = snap!.messages!;
  const people = snap?.people?.people ?? [];
  const [latest, setLatest] = useState<Latest[]>();
  useEffect(() => {
    let current = true;
    cmd<Latest[]>("message-latest")
      .then((all) => current && setLatest(all ?? []))
      .catch(() => current && setLatest((was) => was ?? []));
    return () => {
      current = false;
    };
  }, [mail.changes, people.length]);
  const last = new Map(latest?.map((m) => [m.person, m]));
  const rows = talks(
    people,
    mail,
    snap?.presence,
    (id) => last.get(id)?.at ?? 0,
  );
  const open = rows.find((t) => t.id === talk);
  // Somebody who has written before, or the only one there is, needs no choice.
  const may = rows.filter((t) => t.allowed);
  const first =
    latest && may.length && (may.length === 1 || last.has(may[0].id))
      ? may[0].id
      : undefined;
  useEffect(() => {
    if (!open && first) openMessages(first);
  }, [!open, first]);

  return (
    <section className="chat" aria-label="Messages">
      <nav className="talks" aria-label="Conversations">
        {!rows.length && (
          <div className="nobody">
            <small>
              Connect a device first. Then you can write to it here.
            </small>
            <button onClick={() => app.open("Connect a device")}>
              Connect a device
            </button>
          </div>
        )}
        {may.some((t) => t.person) && (
          <button className="plain new" onClick={() => app.open("New group")}>
            <SquarePen /> New group
          </button>
        )}
        <ul>
          {rows.map((t) => {
            const { unread, person: p } = t;
            const m = last.get(t.id);
            return (
              <li key={t.id}>
                {t.allowed || m || !p ? (
                  <button
                    className="talk"
                    aria-current={talk === t.id ? "true" : undefined}
                    aria-label={
                      (p ? `Messages with ${t.name}` : `Group ${t.name}`) +
                      (unread ? `, ${unread} new` : "") +
                      (snap?.call?.rooms?.[t.id]?.length
                        ? `, ${snap.call.rooms[t.id].length} talking`
                        : "")
                    }
                    onClick={() => openMessages(t.id)}
                  >
                    <Avatar name={t.name} there={t.there} many={!p} />
                    <span className="grow">
                      <strong className="clip">{t.name}</strong>
                      <small className="clip">
                        {t.typing.length
                          ? p
                            ? "Writing…"
                            : `${sentence(t.typing)}: writing…`
                          : m
                            ? brief(m, t)
                            : "Nothing written yet"}
                      </small>
                    </span>
                    <span className="aside">
                      {snap?.call?.rooms?.[t.id]?.length ? (
                        <span
                          className="talking"
                          title={`${snap.call.rooms[t.id].length} talking`}
                        >
                          <AudioLines />
                          {snap.call.rooms[t.id].length}
                        </span>
                      ) : (
                        m && <small>{when(m.at)}</small>
                      )}
                      {unread > 0 ? (
                        <span className="count">{unread}</span>
                      ) : (
                        t.muted && <BellOff aria-label="Muted" />
                      )}
                    </span>
                  </button>
                ) : (
                  <div className="talk">
                    <Avatar name={p.name} />
                    <span className="grow">
                      <strong className="clip">{p.name}</strong>
                      <small>
                        {p.offered.message
                          ? "Not allowed yet"
                          : "Only your own devices and trusted friends"}
                      </small>
                    </span>
                    {p.offered.message ? (
                      <button
                        aria-label={`Allow messages with ${p.name}`}
                        onClick={() =>
                          app.act(
                            "people",
                            JSON.stringify({
                              do: "permission",
                              person: p.id,
                              perm: "message",
                              on: true,
                            }),
                          )
                        }
                      >
                        Allow
                      </button>
                    ) : (
                      <button onClick={() => app.open("Devices")}>
                        Manage
                      </button>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
        <button className="plain jump" onClick={() => app.open("Jump to")}>
          <Search /> Find anything
          <kbd>{navigator.platform.startsWith("Mac") ? "⌘" : "Ctrl"} K</kbd>
        </button>
      </nav>
      {open ? (
        <Thread key={open.id} app={app} talk={open} />
      ) : (
        <div className="nothing">
          <h2>Messages</h2>
          <p>
            What you write goes straight to the other person’s devices,
            encrypted. It waits here while they are off.
          </p>
          {rows.length > 0 && <p>Choose somebody on the left.</p>}
          <small>They have to turn Messages on in their Bloop too, once.</small>
        </div>
      )}
      {open?.person && <Who app={app} person={open.person} />}
      {open?.group && (
        <aside className="who" aria-label={`People in ${open.name}`}>
          <h3>In this group</h3>
          <GroupPanel key={open.id} app={app} g={open.group} />
        </aside>
      )}
    </section>
  );
}

/** The last thing said, for the list. */
const brief = (m: Message, t: Talk) => {
  const words = m.gone ? "Message deleted" : mention(m);
  if (m.news) return `${t.named(m.mine ? "" : m.author)} ${words}`;
  if (m.mine) return `You: ${words}`;
  return t.group ? `${t.named(m.author)}: ${words}` : words;
};

/** Who is there: the devices of a person, and what else can be done. */
function Who({ app, person }: { app: Model; person: Person }) {
  const all = app.snap?.people?.people;
  return (
    <aside className="who" aria-label={`Devices of ${person.name}`}>
      <h3>Devices</h3>
      <ul>
        {person.devices
          .filter((d) => !d.replaces)
          .map((d) => {
            const phone = d.kind === "phone" || app.phoneIds.has(d.key);
            return (
              <li key={d.key}>
                {phone ? <Smartphone /> : <Monitor />}
                <span className="grow">
                  <strong className="clip">{app.deviceName(d.key)}</strong>
                  <small>{app.presenceLabel(d.key)}</small>
                </span>
                {!!app.snap?.reach && reachable(all, d.key) && (
                  <button
                    aria-label={`Reach for ${app.deviceName(d.key)}`}
                    onClick={() => app.openReach(d.key)}
                  >
                    Reach
                  </button>
                )}
              </li>
            );
          })}
      </ul>
      <small>
        End-to-end encrypted. Only these devices and yours can read it.
      </small>
    </aside>
  );
}

function Thread({ app, talk }: { app: Model; talk: Talk }) {
  const { snap, report, fail, attach } = app;
  const { person, group, unread, named } = talk;
  const who = talk.name;
  const mail = snap!.messages!;
  const [page, setPage] = useState<Page>(),
    [limit, setLimit] = useState(PAGE),
    /** Showing the messages around this one instead of the newest. */
    [around, setAround] = useState<number | undefined>(app.sought),
    [query, setQuery] = useState(""),
    [found, setFound] = useState<Message[]>(),
    [fresh, setFresh] = useState<number>(),
    [editing, setEditing] = useState<number>(),
    [going, setGoing] = useState<Going[]>([]);
  const list = useRef<HTMLDivElement>(null),
    box = useRef<HTMLTextAreaElement>(null);
  const typed = query.trim();

  // Asked again whenever something changed. A late answer to an earlier
  // question never replaces a newer one.
  useEffect(() => {
    let current = true;
    cmd<Page>("messages", JSON.stringify({ person: talk.id, limit, around }))
      .then((p) => current && setPage(p))
      .catch((e) => current && report(e));
    return () => {
      current = false;
    };
  }, [talk.id, limit, around, mail.changes]);
  useEffect(() => {
    if (!typed) return setFound(undefined);
    let current = true;
    cmd<Page>("messages", JSON.stringify({ person: talk.id, find: typed }))
      .then((p) => current && setFound(p.messages))
      .catch((e) => current && report(e));
    return () => {
      current = false;
    };
  }, [talk.id, typed, mail.changes]);

  // Stay at the newest message, or keep the one being read where it is when
  // others come or go around it.
  const place = useRef<{
    low: boolean;
    /** Bring the message that was asked for into view once it is here. */
    seek: boolean;
    top?: { seq: string; at: number };
  }>({ low: around === undefined, seek: around !== undefined });
  const seek = (seq: number) => {
    place.current = { low: false, seek: true };
    setPage(undefined);
    setLimit(PAGE);
    setAround(seq);
    setQuery("");
  };
  // Another place in the same conversation was asked for from outside it.
  useEffect(() => {
    if (app.sought === undefined) return;
    seek(app.sought);
    app.seek(undefined);
  }, [app.sought]);
  const messages = page?.messages;
  const last = messages?.at(-1)?.seq ?? 0;
  const settle = useCallback(() => {
    const el = list.current;
    if (el && place.current.low) el.scrollTop = el.scrollHeight;
  }, []);
  const offset = (el: Element, it: Element) =>
    // The lower edge: a name or a day above a message comes and goes.
    it.getBoundingClientRect().bottom - el.getBoundingClientRect().top;
  const [away, setAway] = useState(false);
  const scrolled = () => {
    const el = list.current;
    if (!el) return;
    const below = el.scrollHeight - el.scrollTop - el.clientHeight;
    place.current.low = below < 40;
    setAway(below > el.clientHeight);
    const it = Array.from(el.querySelectorAll<HTMLElement>("[data-seq]")).find(
      (li) => offset(el, li) > 0,
    );
    place.current.top = it && { seq: it.dataset.seq!, at: offset(el, it) };
    // Earlier ones come before the top is reached.
    if (el.scrollTop < 300) earlier();
  };
  const earlier = () => {
    if (!page?.more || limit > page.messages.length) return;
    place.current.low = false;
    setLimit((n) => Math.min(n + PAGE, MOST));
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
  useLayoutEffect(settle, [snap, going, editing]);
  useEffect(() => {
    const el = list.current;
    if (!el) return;
    const o = new ResizeObserver(settle);
    o.observe(el);
    return () => o.disconnect();
  }, [!found]);

  // Read means shown to someone: the window is in front, and the newest
  // message is in view.
  const looking = () =>
    !document.hidden && document.hasFocus() && place.current.low && !typed;
  const told = useRef(0);
  const look = useCallback(() => {
    if (!unread || !last || told.current >= last || !looking()) return;
    told.current = last;
    cmd("message-read", JSON.stringify({ person: talk.id, seq: last }))
      .then(app.refresh)
      .catch(() => {
        told.current = 0;
      });
  }, [unread, last, typed, talk.id]);
  // Where the new ones begin, said once for each time somebody comes back.
  const seen = useRef({ any: false, unread: 0 });
  useEffect(() => {
    if (!messages) return;
    const was = seen.current;
    seen.current = { any: true, unread };
    if (unread && !was.unread && !(was.any && looking()))
      setFresh(messages.filter((m) => !m.mine).at(-unread)?.seq);
  }, [messages, unread]);
  useEffect(() => {
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [look]);

  const saved = drafts.get(talk.id);
  const [text, setText] = useState(saved?.text ?? ""),
    [files, setFiles] = useState<string[]>(saved?.files ?? []),
    [re, setRe] = useState<Message | undefined>(saved?.re),
    [picking, setPicking] = useState<HTMLElement | null>(null);
  useEffect(() => {
    drafts.set(talk.id, { text, files, re });
  }, [talk.id, text, files, re]);
  useEffect(() => box.current?.focus({ preventScroll: true }), []);
  const add = (paths: string[]) =>
    setFiles((now) => [...new Set([...now, ...paths])]);
  // Files dropped on the window go here while it is open.
  useEffect(() => {
    attach.current = add;
    return () => {
      attach.current = undefined;
    };
  }, []);

  const { allowed } = talk;
  const most = files.length ? CAPTION_MAX : TEXT_MAX;
  const long = chars(text.trim()) > most;
  const ready = allowed && !long && (!!text.trim() || !!files.length);
  const newest = () => {
    place.current = { low: true, seek: false };
    setAround(undefined);
    setLimit(PAGE);
    settle();
  };
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);
  /** One after the other, in the order they were written. */
  const turn = useRef<Promise<unknown>>(Promise.resolve());
  function deliver(draft: Draft, keep = true) {
    const g: Going = { ...draft, key: ++keys, at: Date.now() };
    fail("");
    setFresh(undefined);
    setGoing((all) => [...all, g]);
    newest();
    turn.current = turn.current.then(async () => {
      try {
        const id = await cmd<string>(
          "message-send",
          JSON.stringify({ person: talk.id, text: g.text, re: g.re?.id }),
          g.files,
        );
        setGoing((all) => all.map((x) => (x.key === g.key ? { ...x, id } : x)));
        await app.refresh().catch(() => {});
      } catch (e) {
        setGoing((all) => all.filter((x) => x.key !== g.key));
        if (!String(e).includes("Preparing canceled")) report(e);
        // It was not kept, so what was written comes back.
        if (keep) back(g);
      }
    });
  }
  const back = (g: Draft) => {
    const now = drafts.get(talk.id);
    const all: Draft = {
      text: [g.text, now?.text].filter(Boolean).join("\n"),
      files: [...new Set([...g.files, ...(now?.files ?? [])])],
      re: g.re ?? now?.re,
    };
    drafts.set(talk.id, all);
    if (!alive.current) return;
    setText(all.text);
    setFiles(all.files);
    setRe(all.re);
  };
  // Shown until the kept one is on the page.
  const here = new Set(messages?.map((m) => m.id));
  const still = going.filter((g) => !g.id || !here.has(g.id));
  useEffect(() => {
    if (still.length < going.length) setGoing(still);
  }, [messages]);
  function send() {
    if (!ready) return;
    deliver({ text, files, re });
    setText("");
    setFiles([]);
    setRe(undefined);
    box.current?.focus();
  }
  const writing = useRef(0);
  const type = (next: string) => {
    setText(next);
    // The core checks the choice as well, and says nothing without it.
    if (!(group || person?.typing) || !next.trim()) return;
    if (Date.now() - writing.current < 3000) return;
    writing.current = Date.now();
    cmd("message-typing", JSON.stringify({ person: talk.id })).catch(() => {});
  };
  const insert = (emoji: string) => {
    const el = box.current;
    const [a, b] = [
      el?.selectionStart ?? text.length,
      el?.selectionEnd ?? text.length,
    ];
    setPicking(null);
    type(text.slice(0, a) + emoji + text.slice(b));
    requestAnimationFrame(() => {
      el?.focus();
      el?.setSelectionRange(a + emoji.length, a + emoji.length);
    });
  };
  const edit = (seq?: number) => {
    setEditing(seq);
    if (seq === undefined) box.current?.focus();
  };
  const phone = person?.devices.find(
    (d) => !!snap?.call && callable(snap.people?.people, app.phoneIds, d.key),
  );
  const busy = busyWith(snap?.call);
  const room = snap?.call?.room;
  const mine = room?.group === talk.id && !room.why ? room : undefined;
  // Who is inside is asked while somebody looks.
  const looks = !!group?.here && !!snap?.call && !mine;
  useEffect(() => {
    if (!looks) return;
    const look = () =>
      void cmd("room", JSON.stringify({ do: "look", group: talk.id })).catch(
        () => {
          // It is asked again soon.
        },
      );
    look();
    const again = setInterval(look, 30_000);
    return () => clearInterval(again);
  }, [talk.id, looks]);
  const { there } = talk;
  const can = names(group);
  // Whom the words before the cursor begin to call.
  const [caret, setCaret] = useState(0),
    [chosen, setChosen] = useState(0),
    [quiet, setQuiet] = useState("");
  const begun = group ? calling(text, caret) : null;
  const calls = begun
    ? [...can]
        .sort((a, b) => a.localeCompare(b))
        .filter(
          (n) =>
            n !== myName(group) &&
            n.toLowerCase().startsWith(begun.typed) &&
            n.toLowerCase() !== begun.typed.trim(),
        )
    : [];
  const offered = calls.length > 0 && quiet !== text ? calls : [];
  const pickName = Math.min(chosen, offered.length - 1);
  const call = (name: string) => {
    const at = begun!.from + name.length + 2;
    type(`${text.slice(0, begun!.from)}@${name} ${text.slice(caret)}`);
    setCaret(at);
    setChosen(0);
    requestAnimationFrame(() => {
      box.current?.focus();
      box.current?.setSelectionRange(at, at);
    });
  };

  const toNewest = (around !== undefined || away) && !found && (
    <button
      className="newest"
      onClick={() => {
        newest();
        box.current?.focus();
      }}
    >
      Show newest
      {unread > 0 && <span className="count">{unread}</span>}
    </button>
  );
  // A file that asks inside its message does not ask above it as well.
  const filesHere = (messages ?? [])
    .flatMap((m) => (m.files && !m.gone && !m.mine ? [m.files.transfer] : []))
    .join();
  useEffect(() => {
    app.setAskedHere(found ? "" : filesHere);
  }, [filesHere, !found]);
  useEffect(() => () => app.setAskedHere(""), []);

  return (
    <div className="conversation">
      <div className="top">
        <Avatar name={who} there={there} many={!!group} />
        <div className="grow">
          <h2 className="clip">{who}</h2>
          <small className="clip">
            {group
              ? sentence(
                  group.people
                    .filter((p) => !p.left)
                    .map((p) => named(p.me ? "" : p.devices[0])),
                )
              : there
                ? "There now"
                : "Not there. What you write waits"}
          </small>
        </div>
        <input
          type="search"
          aria-label={`Search messages with ${who}`}
          placeholder="Search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query) {
              e.preventDefault();
              setQuery("");
            }
          }}
        />
        <IconButton
          label={talk.muted ? `Unmute ${who}` : `Mute ${who}`}
          onClick={() =>
            person
              ? app.act("people", JSON.stringify(mute(talk.id, talk.muted)))
              : app.act(
                  "group",
                  JSON.stringify({
                    do: "mute",
                    group: talk.id,
                    on: !talk.muted,
                  }),
                )
          }
        >
          {talk.muted ? <BellOff /> : <Bell />}
        </IconButton>
        {group && (
          <IconButton
            label="People in this group"
            onClick={() => app.open("Group")}
          >
            <Users />
          </IconButton>
        )}
        {phone && (
          <button
            className="icon"
            title={`Call ${who}`}
            aria-label={`Call ${who}`}
            disabled={busy}
            onClick={() => app.act("call", phone.key)}
          >
            <Phone />
          </button>
        )}
      </div>
      {group?.here && snap?.call && (
        <RoomRow
          room={mine}
          voices={mine ? voicesIn(app, mine) : []}
          inside={[...new Set((snap.call.rooms?.[talk.id] ?? []).map(named))]}
          busy={!!snap.call.now && snap.call.now.state !== "ended"}
          join={() =>
            app.act("room", JSON.stringify({ do: "join", group: talk.id }))
          }
          turn={(device, to) => mine && turnIn(app, mine, device, to)}
        />
      )}
      {found ? (
        <section className="found" aria-label="Search results">
          <small role="status">
            {found.length ? plural(found.length, "message") : "Nothing found."}
          </small>
          <ol>
            {found.map((m) => (
              <li key={m.seq}>
                <button onClick={() => seek(m.seq)}>
                  <small>
                    {named(m.mine ? "" : m.author)} · {day(m.at)}, {clock(m.at)}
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
          {messages && !page.more && (
            <div className="start">
              <Avatar name={who} many={!!group} />
              <h2>{who}</h2>
              <p>
                {group
                  ? "This is where the group begins. What was written before somebody came is not shown to them."
                  : messages.length || still.length
                    ? `This is where your messages with ${who} begin.`
                    : `Nothing here yet. What you write goes straight to ${who}’s devices, encrypted, and waits here while they are off.`}
              </p>
            </div>
          )}
          <ChatLines
            lines={messages ?? []}
            who={talk.others}
            name={named}
            names={can}
            me={myName(group)}
            stand={talk.stands}
            follow={talk.follows}
            fresh={fresh}
            sought={around}
            editing={editing}
            edit={edit}
            open={(url) => cmd("open-link", url).catch((e) => report(e))}
            can={
              allowed
                ? {
                    change: async (m, change) => {
                      try {
                        await cmd(
                          "message-alter",
                          JSON.stringify({
                            person: talk.id,
                            seq: m.seq,
                            change,
                          }),
                        );
                      } catch (e) {
                        throw new Error(explain(e));
                      }
                      await app.refresh().catch(() => {});
                    },
                    reply: (m) => {
                      setRe(m);
                      box.current?.focus();
                    },
                    again: (m) => deliver({ text: m.text, files: [] }, false),
                    copy: (words) => cmd("copy", words),
                  }
                : undefined
            }
          >
            {(m) => (
              <>
                {m.files && !m.gone && (
                  <Attached
                    m={m}
                    f={m.files}
                    talk={talk}
                    app={app}
                    loaded={settle}
                  />
                )}
                {m.voice && !m.gone && (
                  <VoicePlayer
                    voice={m.voice}
                    load={() => sound(talk.id, m.author, m.id)}
                  />
                )}
              </>
            )}
          </ChatLines>
          {around === undefined && still.length > 0 && (
            <ol className="lines" aria-label="On their way">
              {still.map((g) => (
                <li key={g.key} className="said mine first going">
                  <Avatar name="You" />
                  <div className="body">
                    <div className="from">
                      <strong>You</strong>
                      <small>{clock(g.at)}</small>
                    </div>
                    {g.files.map((f) => (
                      <small key={f}>{basename(f)}</small>
                    ))}
                    {g.text && <p className="rich">{g.text.trim()}</p>}
                    {g.files.length > 0 && !g.id && (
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
                  </div>
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
      {allowed ? (
        <div className={app.drag ? "composer over" : "composer"}>
          {toNewest}
          {re && (
            <div className="answering">
              <small className="clip">
                Reply to {re.mine ? "yourself" : named(re.author)}:{" "}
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
          {offered.length > 0 && (
            <ul id="calls" className="calls" role="listbox" aria-label="People">
              {offered.map((n, i) => (
                <li
                  key={n}
                  id={`calls-${i}`}
                  role="option"
                  aria-selected={i === pickName}
                  onPointerDown={(e) => {
                    e.preventDefault();
                    call(n);
                  }}
                >
                  <Avatar name={n} many={n === "everyone"} />
                  <span className="clip">{n}</span>
                </li>
              ))}
            </ul>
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
          <form
            className="compose"
            onSubmit={(e) => {
              e.preventDefault();
              send();
            }}
          >
            <IconButton
              label="Attach files"
              type="button"
              onClick={() =>
                cmd<string[]>("pick", "files")
                  .then(add)
                  .catch((e) => report(e))
              }
            >
              <Paperclip />
            </IconButton>
            <textarea
              ref={box}
              rows={1}
              aria-label={`Message to ${who}`}
              placeholder={`Message ${who}`}
              value={text}
              aria-controls={offered.length ? "calls" : undefined}
              aria-activedescendant={
                offered.length ? `calls-${pickName}` : undefined
              }
              onChange={(e) => {
                type(e.target.value);
                setCaret(e.target.selectionStart);
                setChosen(0);
              }}
              onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
              onPaste={(e) => {
                // Copied files or a picture, not words.
                if (e.clipboardData.getData("text/plain")) return;
                e.preventDefault();
                cmd<string[]>("paste")
                  .then(add)
                  .catch((err) => report(err));
              }}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return;
                if (offered.length) {
                  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
                  if (step || ["Enter", "Tab", "Escape"].includes(e.key))
                    e.preventDefault();
                  if (step)
                    return setChosen(
                      (pickName + step + offered.length) % offered.length,
                    );
                  if (e.key === "Escape") return setQuiet(text);
                  if (e.key === "Enter" || e.key === "Tab")
                    return call(offered[pickName]);
                }
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  send();
                } else if (e.key === "Escape" && re) {
                  setRe(undefined);
                } else if (e.key === "ArrowUp" && !text) {
                  const mine = [...(messages ?? [])]
                    .reverse()
                    .find((m) => m.mine && !m.gone && !m.voice && m.text);
                  if (!mine) return;
                  e.preventDefault();
                  edit(mine.seq);
                }
              }}
            />
            <button
              type="button"
              className="icon"
              title="Emoji"
              aria-label="Emoji"
              aria-haspopup="dialog"
              onClick={(e) => setPicking(e.currentTarget)}
            >
              <Smile />
            </button>
            <button
              className="icon send"
              title="Send"
              aria-label="Send"
              disabled={!ready}
            >
              <SendHorizontal />
            </button>
          </form>
          {picking && (
            <EmojiPicker
              at={picking}
              pick={insert}
              close={() => setPicking(null)}
            />
          )}
          <small className="writing" role="status">
            {talk.typing.length > 0 &&
              `${sentence(talk.typing)} ${talk.typing.length > 1 ? "are" : "is"} writing…`}
          </small>
          {long && (
            <small className="caution" role="alert">
              Keep it under {most.toLocaleString()} characters.
            </small>
          )}
        </div>
      ) : (
        <div className="composer closed">
          {toNewest}
          {group ? (
            <small>
              {group.here
                ? "Nobody else is in this group."
                : "You are no longer in this group."}
            </small>
          ) : (
            <>
              <small>Messages are off for {who}.</small>
              <button onClick={() => app.open("Devices")}>
                Manage devices
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
}
