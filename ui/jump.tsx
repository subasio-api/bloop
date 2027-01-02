// Jump to anything: a part of Bloop, a person, or a message of long ago.
// Opened with Command K or Control K, and used without the mouse.
import { useEffect, useRef, useState } from "react";
import { cmd } from "./api";
import { Avatar } from "./chat-lines";
import { clock, day } from "./format";
import { mention, type Message } from "./message-rules";
import { WORDS } from "./module-switches";
import type { Model } from "./model";
import type { Place } from "./sections";

type Hit = Message & { person: string };
type To = {
  key: string;
  name: string;
  detail?: string;
  face?: boolean;
  many?: boolean;
  go(): void;
};
const starts = (name: string, typed: string) => {
  const has = name.toLowerCase().split(/\s+/);
  return typed
    .toLowerCase()
    .split(/\s+/)
    .every((w) => has.some((h) => h.startsWith(w)));
};

export function JumpDialog({ app }: { app: Model }) {
  if (app.modal !== "Jump to") return null;
  return <Jump app={app} />;
}
function Jump({ app }: { app: Model }) {
  const { snap, openMessages } = app;
  const [typed, setTyped] = useState(""),
    [hits, setHits] = useState<Hit[]>([]),
    [at, setAt] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const messages = !!snap?.messages;
  const q = typed.trim();
  useEffect(() => {
    if (!messages || q.length < 2) return setHits([]);
    let current = true;
    cmd<{ messages: Hit[] }>("messages", JSON.stringify({ find: q }))
      .then((p) => current && setHits(p.messages))
      .catch(() => current && setHits([]));
    return () => {
      current = false;
    };
  }, [q, messages]);
  const people = snap?.people?.people ?? [];
  const groups = (messages && snap?.messages?.groups) || [];
  const who = (id: string) =>
    people.find((p) => p.id === id)?.name ??
    groups.find((g) => g.key === id)?.name ??
    "";
  const places: Place[] = [
    "send",
    ...(["message", "interact", "reach"] as const).filter((m) =>
      snap?.modules?.includes(m),
    ),
  ];
  const all: To[] = [
    ...(messages ? people : [])
      .filter((p) => p.effective.message && starts(p.name, q))
      .map((p) => ({
        key: p.id,
        name: p.name,
        detail: "Messages",
        face: true,
        go: () => openMessages(p.id),
      })),
    ...groups
      .filter((g) => starts(g.name, q))
      .map((g) => ({
        key: g.key,
        name: g.name,
        detail: "Group",
        face: true,
        many: true,
        go: () => openMessages(g.key),
      })),
    ...places
      .map((p) => ({ p, name: p === "send" ? "Send" : WORDS[p][0] }))
      .filter(({ name }) => starts(name, q))
      .map(({ p, name }) => ({
        key: `place:${p}`,
        name,
        detail: "Go there",
        go: () => {
          app.go(p);
          app.close();
        },
      })),
    ...hits.map((m) => ({
      key: `${m.person}:${m.seq}`,
      name: mention(m),
      detail: `${m.mine ? "You to " : m.person.startsWith("g:") ? "In " : ""}${who(m.person)} · ${day(m.at)}, ${clock(m.at)}`,
      go: () => openMessages(m.person, m.seq),
    })),
  ];
  const now = Math.min(at, all.length - 1);
  useEffect(() => {
    list.current?.children[now]?.scrollIntoView({ block: "nearest" });
  }, [now]);
  return (
    <div className="jumping">
      <input
        type="search"
        className="wide"
        role="combobox"
        aria-expanded="true"
        aria-controls="jump-list"
        aria-activedescendant={all.length ? `jump-${now}` : undefined}
        aria-label="Find a person, a message or a place"
        placeholder={
          messages ? "A person, a word somebody wrote, or a place" : "A place"
        }
        // The dialog puts the cursor here when it opens.
        ref={(el) => el?.setAttribute("autofocus", "")}
        value={typed}
        onChange={(e) => {
          setTyped(e.target.value);
          setAt(0);
        }}
        onKeyDown={(e) => {
          const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
          if (step && all.length) {
            e.preventDefault();
            setAt((now + step + all.length) % all.length);
          } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
            e.preventDefault();
            all[now]?.go();
          }
        }}
      />
      <ul id="jump-list" role="listbox" aria-label="Found" ref={list}>
        {all.map((t, i) => (
          <li
            key={t.key}
            id={`jump-${i}`}
            role="option"
            aria-selected={i === now}
            onPointerMove={() => setAt(i)}
            onClick={t.go}
          >
            {t.face && <Avatar name={t.name} many={t.many} />}
            <span className="grow">
              <strong className="clip">{t.name}</strong>
              <small className="clip">{t.detail}</small>
            </span>
          </li>
        ))}
      </ul>
      {!all.length && <small role="status">Nothing found.</small>}
    </div>
  );
}
