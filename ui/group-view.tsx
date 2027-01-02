// Making a group, and who is in one. There is no server: the computer that
// made a group says who is in it, and everybody else can only leave.
import { useEffect, useState } from "react";
import { Crown, UserMinus } from "lucide-react";
import { cmd } from "./api";
import { Avatar } from "./chat-lines";
import { IconButton } from "./controls";
import type { GroupView } from "./message-rules";
import type { Model } from "./model";
import type { Person } from "./people-view";
import { list, members } from "./talks";

/** As many as the core takes, with this person. */
export const MOST = 8;
const NAME = 60;

const group = <T = null,>(what: object) =>
  cmd<T>("group", JSON.stringify(what));

function People({
  from,
  chosen,
  choose,
  room,
}: {
  from: Person[];
  chosen: string[];
  choose(ids: string[]): void;
  room: number;
}) {
  return (
    <ul className="choose" aria-label="People">
      {from.map((p) => {
        const on = chosen.includes(p.id);
        return (
          <li key={p.id}>
            <label>
              <input
                type="checkbox"
                checked={on}
                disabled={!on && chosen.length >= room}
                onChange={() =>
                  choose(
                    on ? chosen.filter((x) => x !== p.id) : [...chosen, p.id],
                  )
                }
              />
              <Avatar name={p.name} />
              <span className="clip">{p.name}</span>
            </label>
          </li>
        );
      })}
    </ul>
  );
}

export function NewGroupDialog({ app }: { app: Model }) {
  if (app.modal !== "New group") return null;
  return <NewGroup app={app} />;
}
function NewGroup({ app }: { app: Model }) {
  const [name, setName] = useState(""),
    [chosen, choose] = useState<string[]>([]),
    [busy, setBusy] = useState(false);
  const from = (app.snap?.people?.people ?? []).filter(
    (p) => p.effective.message,
  );
  const names = from.filter((p) => chosen.includes(p.id)).map((p) => p.name);
  return (
    <form
      className="new-group"
      onSubmit={(e) => {
        e.preventDefault();
        if (busy || !chosen.length) return;
        setBusy(true);
        group<string>({ do: "make", name, people: chosen })
          .then(async (key) => {
            await app.refresh();
            app.openMessages(key);
          })
          .catch((err) => {
            setBusy(false);
            app.report(err);
          });
      }}
    >
      <label>
        Name
        <input
          className="wide"
          maxLength={NAME}
          value={name}
          placeholder={list(names) || "What it is about"}
          ref={(el) => el?.setAttribute("autofocus", "")}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      {from.length ? (
        <People from={from} chosen={chosen} choose={choose} room={MOST - 1} />
      ) : (
        <p>Allow messages with somebody first. Then they can be in a group.</p>
      )}
      <small>
        Up to {MOST} people. They can write to each other in this group, also
        those who don’t know each other. It gives them nothing else.
      </small>
      <button className="primary" disabled={!chosen.length || busy}>
        Make group
      </button>
    </form>
  );
}

export function GroupDialog({ app }: { app: Model }) {
  const g = app.snap?.messages?.groups?.find((g) => g.key === app.talk);
  if (app.modal !== "Group" || !g) return null;
  return <GroupPanel app={app} g={g} />;
}
/** Who is in a group, and what can be done about it. */
export function GroupPanel({ app, g }: { app: Model; g: GroupView }) {
  const people = app.snap?.people?.people ?? [];
  const all = members(g, people, app.snap?.presence);
  const [name, setName] = useState<string>(),
    [chosen, choose] = useState<string[]>(),
    [sure, setSure] = useState<string>();
  const act = async (what: object) => {
    try {
      await group({ ...what, group: g.key });
      await app.refresh();
      return true;
    } catch (e) {
      app.report(e);
      return false;
    }
  };
  // Whoever is there is asked about while somebody looks.
  useEffect(() => {
    if (!g.here) return;
    const look = () =>
      group({ do: "look", group: g.key }).catch(() => {
        // It is asked again soon.
      });
    void look();
    const again = setInterval(look, 30_000);
    return () => clearInterval(again);
  }, [g.key, g.here]);
  const inside = new Set(all.filter((m) => !m.left).flatMap((m) => m.devices));
  const count = all.filter((m) => !m.left).length;
  const more = people.filter(
    (p) => p.effective.message && !p.devices.some((d) => inside.has(d.key)),
  );
  return (
    <div className="group">
      <ul aria-label="In this group">
        {all.map((m) => (
          <li key={m.devices[0]} className={m.left ? "left" : ""}>
            <Avatar name={m.name} there={m.there && !m.left} />
            <span className="grow">
              <strong className="clip">{m.name}</strong>
              <small>
                {m.left
                  ? "Left"
                  : m.me
                    ? "This computer"
                    : m.there
                      ? "There now"
                      : "Not there"}
              </small>
            </span>
            {m.maker && (
              <Crown aria-label="Made this group" className="maker" />
            )}
            {g.mine && !m.me && !m.left && sure !== m.devices[0] && (
              <IconButton
                label={`Remove ${m.name}`}
                onClick={() => setSure(m.devices[0])}
              >
                <UserMinus />
              </IconButton>
            )}
            {sure === m.devices[0] && (
              <div className="sure" role="group" aria-label="Remove?">
                <small>
                  {m.name} gets nothing new, and keeps what they already have.
                </small>
                <button
                  className="danger"
                  autoFocus
                  onClick={() => {
                    setSure(undefined);
                    void act({ do: "change", without: [m.devices[0]] });
                  }}
                >
                  Remove {m.name}
                </button>
                <button onClick={() => setSure(undefined)}>Keep</button>
              </div>
            )}
          </li>
        ))}
      </ul>
      {g.mine && g.here && (
        <>
          {chosen ? (
            <>
              <People
                from={more}
                chosen={chosen}
                choose={choose}
                room={MOST - count}
              />
              <div className="actions">
                <button
                  className="primary"
                  disabled={!chosen.length}
                  onClick={() =>
                    void act({ do: "change", add: chosen }).then(
                      (ok) => ok && choose(undefined),
                    )
                  }
                >
                  Add
                </button>
                <button onClick={() => choose(undefined)}>Cancel</button>
              </div>
            </>
          ) : (
            more.length > 0 &&
            count < MOST && (
              <button onClick={() => choose([])}>Add people</button>
            )
          )}
          {name === undefined ? (
            <button onClick={() => setName(g.name)}>Rename</button>
          ) : (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void act({ do: "change", name }).then(
                  (ok) => ok && setName(undefined),
                );
              }}
            >
              <input
                aria-label="Name of the group"
                maxLength={NAME}
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
              <button disabled={!name.trim()}>Save name</button>
            </form>
          )}
        </>
      )}
      {!g.here ? (
        <>
          <small>You are no longer in this group. You can still read it.</small>
          <button
            className="danger"
            onClick={() =>
              void act({ do: "forget" }).then((ok) => {
                if (!ok) return;
                app.close();
                app.openMessages("");
              })
            }
          >
            Delete this chat here
          </button>
        </>
      ) : sure === "leave" ? (
        <div className="sure" role="group" aria-label="Leave?">
          <small>
            {g.mine
              ? "You made this group. Without you nobody can be added or removed any more."
              : "Whoever made it can add you again."}
          </small>
          <button
            className="danger"
            autoFocus
            onClick={() => {
              setSure(undefined);
              void act({ do: "leave" });
            }}
          >
            Leave group
          </button>
          <button onClick={() => setSure(undefined)}>Stay</button>
        </div>
      ) : (
        <button onClick={() => setSure("leave")}>Leave</button>
      )}
      <small>
        End-to-end encrypted. Only the people in this group can read it.
        {!g.mine &&
          ` Only ${all[0].name === "You" ? "your other computer" : all[0].name} can add or remove people.`}
      </small>
    </div>
  );
}
