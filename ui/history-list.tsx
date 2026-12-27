import { Fragment, useEffect, useRef, useState } from "react";
import { Check, Clipboard, File, FolderOpen, Inbox } from "lucide-react";
import { size } from "./people-view";
import { routeLabel } from "./route";
import { canReply, QuickNote, Thread } from "./history-thread";
import { SendAgain, missingNotice } from "./send-again";
import { FileList, routeText } from "./history-entry";
import { HistoryEmpty } from "./history-empty";
import { cmd } from "./api";
import { clock, day } from "./format";
import type { Op } from "./ops";
import type { Job } from "./types";
import type { Model } from "./model";

export function HistoryList({ app }: { app: Model }) {
  const {
    snap,
    history,
    prefs,
    deviceName,
    personDevice,
    retryable,
    act,
    refresh,
    report,
    fail,
    copiedText,
    setCopiedText,
  } = app;
  const [historyOpen, setHistoryOpen] = useState(false);
  /** Reply drafts by history entry, and the entry whose reply is on its way. */
  const [replyDrafts, setReplyDrafts] = useState<Record<number, string>>({}),
    [writing, setWriting] = useState<number | null>(null),
    [replying, setReplying] = useState<number | null>(null);
  const [noteTo, setNoteTo] = useState(""),
    [noteDraft, setNoteDraft] = useState(""),
    [noting, setNoting] = useState(false),
    [againing, setAgaining] = useState(false);
  const seenFailures = useRef(new Set<string>());
  useEffect(() => {
    for (const j of snap?.jobs ?? []) {
      if (["Failed", "Declined"].includes(j.state)) {
        if (!seenFailures.current.has(j.id)) {
          seenFailures.current.add(j.id);
          setHistoryOpen(true);
        }
      } else {
        seenFailures.current.delete(j.id);
      }
    }
  }, [snap?.jobs]);
  /** Send a reply from a history entry; its draft clears once delivered. */
  async function reply(op: Op, value: string) {
    const { at } = JSON.parse(value) as { at: number };
    setReplying(at);
    if (await act(op, value)) setReplyDrafts((d) => ({ ...d, [at]: "" }));
    setReplying(null);
  }
  async function quickNote(op: Op, value: string) {
    setNoting(true);
    if (await act(op, value)) setNoteDraft("");
    setNoting(false);
  }
  const outcome = (j: Job) => {
    const other = j.peer ? personDevice(j.peer) : "";
    const direction = other && (j.sending ? `To ${other}` : `From ${other}`);
    const state =
      j.state === "Failed" && j.failed > 0 && j.failed < j.count
        ? "Partly saved"
        : j.state === "Held"
          ? "Held for you"
          : j.sending && j.held && j.state === "Complete"
            ? "Held for recipient"
            : j.state;
    return [state, direction].filter(Boolean).join(" · ");
  };
  return (
    <>
      <section className="history">
        <button
          className="history-toggle"
          aria-expanded={historyOpen}
          onClick={() => setHistoryOpen(!historyOpen)}
        >
          <span>
            <Inbox /> Transfer history <small>{history.length}</small>
          </span>
          <span>{historyOpen ? "Hide" : "Show"}</span>
        </button>
        {historyOpen && (
          <QuickNote
            devices={Object.keys(prefs?.saved ?? {}).map((id) => ({
              id,
              name: deviceName(id),
            }))}
            to={noteTo}
            pick={setNoteTo}
            draft={noteDraft}
            edit={setNoteDraft}
            sending={noting}
            act={quickNote}
          />
        )}
        {historyOpen && <HistoryEmpty count={history.length} />}
        {historyOpen &&
          history.map((j, i) => (
            <Fragment key={j.at}>
              {(!i || day(history[i - 1].at) !== day(j.at)) && (
                <h3>{day(j.at)}</h3>
              )}
              <article>
                <div className="row">
                  {j.state === "Complete" ? <Check /> : <File />}
                  <div className="grow">
                    <strong className="clip">
                      {j.state === "Note" ? "Quick note" : j.file || "Ticket"}
                      {j.count > 1 ? ` · ${j.count} files` : ""}
                    </strong>
                    <small>
                      {outcome(j)}
                      {j.state !== "Note" && routeText(j.route)
                        ? ` · ${routeLabel(routeText(j.route))}`
                        : ""}{" "}
                      · {clock(j.at)}{" "}
                      {j.total > 0 && <code>{size(j.total)}</code>}
                    </small>
                    {j.message && <p className="message">{j.message}</p>}
                    {j.error && (
                      <small className="connection-hint">{j.error}</small>
                    )}
                    <FileList job={j} act={act} />
                    {j.notes.some((note) => !j.error.includes(note)) && (
                      <details className="notes">
                        <summary>
                          {j.notes.length}{" "}
                          {j.notes.length === 1 ? "note" : "notes"}
                        </summary>
                        {j.notes.map((note) => (
                          <small key={note}>{note}</small>
                        ))}
                      </details>
                    )}
                    {canReply(j) &&
                    !j.replies?.length &&
                    !replyDrafts[j.at] &&
                    writing !== j.at ? (
                      <button
                        className="plain reply-to"
                        aria-label={`Reply to ${j.peer ? personDevice(j.peer) : "them"} about ${j.file}`}
                        onClick={() => setWriting(j.at)}
                      >
                        Reply
                      </button>
                    ) : (
                      <Thread
                        job={j}
                        who={j.peer ? personDevice(j.peer) : "Them"}
                        draft={replyDrafts[j.at] ?? ""}
                        edit={(text) =>
                          setReplyDrafts((d) => ({ ...d, [j.at]: text }))
                        }
                        sending={replying === j.at}
                        act={reply}
                      />
                    )}
                  </div>
                  {/* A changed file needs a new selection; retrying the old one cannot work. */}
                  {retryable.has(j.id) &&
                    j.state !== "Complete" &&
                    !j.error.includes("Select it again") && (
                      <button onClick={() => act("retry", j.id)}>Retry</button>
                    )}
                  <SendAgain
                    job={j}
                    devices={Object.keys(prefs?.saved ?? {}).map((id) => ({
                      id,
                      name: deviceName(id),
                    }))}
                    busy={againing}
                    send={(value) => {
                      fail("");
                      setAgaining(true);
                      cmd<{ missing: string[] }>("send-again", value)
                        .then(async (r) => {
                          await refresh();
                          const note = missingNotice(r?.missing);
                          if (note) fail(note);
                        })
                        .catch((e) => report(e))
                        .finally(() => setAgaining(false));
                    }}
                  />
                  {j.path && ["Complete", "Failed"].includes(j.state) && (
                    <button onClick={() => act("reveal", String(j.at))}>
                      <FolderOpen /> Show in folder
                    </button>
                  )}
                  {j.path &&
                    j.state === "Complete" &&
                    !j.sending &&
                    j.count === 1 &&
                    j.file.toLowerCase().endsWith(".txt") && (
                      <button
                        onClick={() =>
                          cmd("copy-text", String(j.at))
                            .then(() => setCopiedText(String(j.at)))
                            .catch((e) => report(e))
                        }
                      >
                        <Clipboard />{" "}
                        {copiedText === String(j.at) ? "Copied" : "Copy text"}
                      </button>
                    )}
                </div>
              </article>
            </Fragment>
          ))}
        {historyOpen && history.length > 0 && (
          <button className="plain" onClick={() => act("clear-history")}>
            Clear history
          </button>
        )}
      </section>
    </>
  );
}
