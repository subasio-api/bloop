import {
  ArrowDownToLine,
  ArrowUpFromLine,
  Pause,
  Play,
  Ticket,
  X,
} from "lucide-react";
import { size } from "./people-view";
import { routeLabel, slowRouteHint } from "./route";
import { IconButton } from "./controls";
import { cmd } from "./api";
import { timeLeft } from "./format";
import type { Job, QR } from "./types";
import type { Model } from "./model";

export function TransferList({ app }: { app: Model }) {
  const { snap, busy, moving, deviceName, act, code, open, report } = app;
  const progressLabel = (j: Job) =>
    j.state === "Holding"
      ? "Keeping it safe until you’re back"
      : j.state !== "Transferring"
        ? j.state
        : j.done >= j.total
          ? "Verifying…"
          : j.stalled
            ? "Waiting for the other device…"
            : "Transferring";
  return (
    <>
      {(busy || moving.length > 0) && (
        <section className="transfers">
          <h2>Active transfers</h2>
          {busy && (
            <article role="status">
              <div className="row">
                <div className="grow">
                  <strong>{busy}</strong>
                  {snap?.preparing && (
                    <small>
                      <code>
                        {size(snap.preparing.done)} /{" "}
                        {size(snap.preparing.total)}
                      </code>
                    </small>
                  )}
                </div>
                {snap?.preparing && (
                  <IconButton
                    label="Cancel"
                    onClick={() => act("cancel-prepare")}
                  >
                    <X />
                  </IconButton>
                )}
              </div>
              {snap?.preparing && (
                <progress
                  value={snap.preparing.done}
                  max={snap.preparing.total || 1}
                />
              )}
            </article>
          )}
          {moving.map((j) => {
            const active = ["Transferring", "Paused"].includes(j.state);
            return (
              <article key={j.id}>
                <div className="row">
                  {j.sending ? <ArrowUpFromLine /> : <ArrowDownToLine />}
                  <div className="grow">
                    <strong className="clip">
                      {j.file || "Ticket"}
                      {j.count > 1 ? " · " + j.count + " files" : ""}
                    </strong>
                    <small>
                      {j.state === "Queued"
                        ? (j.error ? "Queued for " : "Connecting to ") +
                          deviceName(j.peer) +
                          " · Keep the original in place"
                        : progressLabel(j)}{" "}
                      {j.total > 0 && (
                        <code>
                          {size(j.done)} / {size(j.total)}
                        </code>
                      )}{" "}
                      {(active || j.state === "Awaiting acceptance") &&
                        j.route && <> · {routeLabel(j.route)}</>}
                    </small>
                    {j.error && (
                      <small className="connection-hint">{j.error}</small>
                    )}
                    {!j.error && slowRouteHint(j) && (
                      <small className="connection-hint">
                        {slowRouteHint(j)}
                      </small>
                    )}
                  </div>
                  {active && j.state !== "Paused" && (
                    <div>
                      <code>{j.speed.toFixed(1)} MB/s</code>
                      <small>
                        {j.speed > 0
                          ? timeLeft((j.total - j.done) / 1e6 / j.speed)
                          : j.stalled || j.done >= j.total
                            ? ""
                            : "Estimating…"}
                      </small>
                    </div>
                  )}
                  {active &&
                    (j.state === "Paused" ? (
                      <IconButton
                        label="Resume"
                        onClick={() => act("resume", j.id)}
                      >
                        <Play />
                      </IconButton>
                    ) : (
                      <IconButton
                        label="Pause"
                        onClick={() => act("pause", j.id)}
                      >
                        <Pause />
                      </IconButton>
                    ))}
                  {j.state === "Sharing" && (
                    <button
                      onClick={() =>
                        cmd<QR>("share-ticket", j.id)
                          .then((q) => {
                            code(q);
                            open("Share ticket");
                          })
                          .catch((e) => report(e))
                      }
                    >
                      <Ticket /> View ticket
                    </button>
                  )}
                  <IconButton
                    label="Cancel"
                    onClick={() => act("cancel", j.id)}
                  >
                    <X />
                  </IconButton>
                </div>
                {active && <progress value={j.done} max={j.total || 1} />}
              </article>
            );
          })}
        </section>
      )}
    </>
  );
}
