// The files of a message, with everything that can be done with them now.
import { useState } from "react";
import { File, FolderOpen, Pause, Play, X } from "lucide-react";
import { IconButton } from "./controls";
import { clock, day, pace, timeLeft } from "./format";
import {
  linked,
  movingText,
  overDetail,
  overText,
  shared,
  unknownText,
  type Message,
  type MessageFiles,
} from "./message-rules";
import { expiryText, heldExpiresAt } from "./people-rules";
import { plural, size } from "./people-view";
import { HeldCard, Preview, RequestCard } from "./request-cards";
import type { Model } from "./model";
import type { Talk } from "./talks";
import type { Job } from "./types";

const toggled = (all: number[], k: number) =>
  all.includes(k) ? all.filter((x) => x !== k) : [...all, k];

/** The least a person of a group keeps what was sent, before it is known. */
const WEEK = 7 * 24 * 60 * 60 * 1000;
const OVER = ["Complete", "Held", "Canceled", "Failed", "Declined"];

export function Attached({
  m,
  f,
  talk,
  app,
  loaded,
}: {
  m: Message;
  f: MessageFiles;
  talk: Talk;
  app: Model;
  loaded: () => void;
}) {
  const who = m.mine ? talk.others : talk.named(m.author);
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
      {line && <small role="status">{line}</small>}
      {more && <small className="connection-hint">{more}</small>}
    </>
  );
  // One of mine in a group: how it is with everybody it was offered to.
  if (m.mine && talk.group) {
    const all = shared(f, snap?.jobs ?? [], snap?.history ?? []);
    const line = (j: Job) => {
      const name = talk.named(j.peer);
      if (OVER.includes(j.state)) return overText(j, name);
      return j.state === "Transferring" && j.done < j.total && !j.stalled
        ? `Sending to ${name}, ${Math.floor((100 * j.done) / (j.total || 1))}%`
        : movingText(j, name);
    };
    return (
      <>
        {picture}
        {row(all.length ? "" : "How the files went is no longer known here.")}
        <ul className="each" aria-label={`Who has ${f.name}`}>
          {all.map((j) => (
            <li key={j.peer}>
              <small>{line(j)}</small>
              {!OVER.includes(j.state) ? (
                <IconButton
                  label={`Cancel ${f.name} for ${talk.named(j.peer)}`}
                  onClick={() => act("cancel", j.id)}
                >
                  <X />
                </IconButton>
              ) : (
                j.state !== "Complete" &&
                retryable.has(j.id) && (
                  <button
                    aria-label={`Retry ${f.name} for ${talk.named(j.peer)}`}
                    onClick={() => act("retry", j.id)}
                  >
                    Retry
                  </button>
                )
              )}
            </li>
          ))}
        </ul>
      </>
    );
  }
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
            heldExpiresAt(
              h.heldAt,
              h.expiryHint,
              talk.person?.hold_expiry_ms ?? WEEK,
            ),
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
                ` · ${pace(j.speed)} · ${timeLeft((j.total - j.done) / 1e6 / j.speed)}`}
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
            : f.here === null
              ? "Not on this computer. It may be on another device of yours"
              : "Not here yet, or cleared from your history",
      )}
    </>
  );
}
