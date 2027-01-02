// The required-update screen and the optional-update line. Rendered from the
// updater status the desktop core reports (transfer_core::update): no window
// or Tauri dependency here, so it renders from mocked values in tests.
//
// The screen appears only once a required release has been downloaded and
// its signature checked. It has no Dismiss: sending and pairing stay refused
// until the new release is installed. Running transfers finish first, and
// held files, history and devices stay on this computer untouched.

import type { ReactNode } from "react";

export type UpdatePhase =
  "idle" | "checking" | "downloading" | "ready" | "installing" | "failed";
export type UpdateStatus = {
  phase: UpdatePhase;
  version: string;
  required: boolean;
  done: number;
  total: number;
  error: string;
};
/** An operation the screen asks the desktop core to do. */
export type UpdateOp = "update-install" | "update-check" | "update-manual";

/** True while a required update replaces the whole workspace, so no Send,
 * Pair or Phone control exists to press. Same rule main.tsx renders by. */
export function blocksWorkspace(u?: Pick<UpdateStatus, "required">) {
  return !!u?.required;
}

/** Whole percent downloaded, or null while the size is unknown. */
export function percent(u: Pick<UpdateStatus, "done" | "total">) {
  if (!u.total || u.total <= 0) return null;
  return Math.max(0, Math.min(100, Math.floor((u.done / u.total) * 100)));
}

/** Why "Update and restart" waits, or "" when it may start now. */
export function installWait(
  transfers: number,
  sharing: boolean,
  talking = false,
) {
  if (transfers > 0)
    return `Waiting for ${transfers === 1 ? "1 transfer" : `${transfers} transfers`} to finish. Nothing is interrupted.`;
  if (sharing) return "Stop phone sharing to update.";
  if (talking) return "Hang up to update.";
  return "";
}

export type GateText = {
  title: string;
  detail: string;
  /** Why the install waits; "" when it may start. */
  wait: string;
  actions: UpdateOp[];
};
/** What the screen says and offers, by updater phase. */
export function gateText(
  u: UpdateStatus,
  transfers = 0,
  sharing = false,
  talking = false,
): GateText {
  const name = u.version ? `Bloop ${u.version}` : "A new Bloop";
  const keep =
    "Your files, held transfers, history and devices stay on this computer.";
  switch (u.phase) {
    case "checking":
      return {
        title: "Checking the update…",
        detail: keep,
        wait: "",
        actions: [],
      };
    case "downloading": {
      const p = percent(u);
      return {
        title: `Downloading ${name}${p === null ? "…" : ` · ${p}%`}`,
        detail: keep,
        wait: "",
        actions: [],
      };
    }
    case "installing":
      return {
        title: `Installing ${name}…`,
        detail: "Bloop restarts by itself when it is done.",
        wait: "",
        actions: [],
      };
    case "failed":
      return {
        title: "The update did not finish",
        detail: u.error || keep,
        wait: "",
        actions: ["update-check", "update-manual"],
      };
    case "ready":
    default:
      return {
        title: `Update to ${name} to keep using Bloop`,
        detail: `This version can no longer send or pair. ${keep}`,
        wait: installWait(transfers, sharing, talking),
        actions: ["update-install", "update-manual"],
      };
  }
}

const LABELS: Record<UpdateOp, string> = {
  "update-install": "Update and restart",
  "update-check": "Try again",
  "update-manual": "Download from GitHub",
};
export const actionLabel = (op: UpdateOp) => LABELS[op];

/** The blocking screen; nothing when no required update is known. */
export function UpdateGate({
  update,
  transfers,
  sharing,
  talking = false,
  busy,
  act,
  error = "",
  children,
}: {
  update?: UpdateStatus;
  transfers: number;
  sharing: boolean;
  /** Somebody is in a call or a voice room. */
  talking?: boolean;
  /** An update operation is on its way. */
  busy: boolean;
  act: (op: UpdateOp) => void;
  /** Why the last operation was refused, as Bloop says it. */
  error?: string;
  /** What still goes on and needs its buttons, such as a call. */
  children?: ReactNode;
}) {
  if (!update?.required) return null;
  const text = gateText(update, transfers, sharing, talking);
  const p = update.phase === "downloading" ? percent(update) : null;
  return (
    <section
      className="update-gate"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="update-gate-title"
      aria-describedby="update-gate-detail"
    >
      <div className="sheet">
        <h2 id="update-gate-title">{text.title}</h2>
        <p id="update-gate-detail">{text.detail}</p>
        {p !== null && (
          <progress max={100} value={p} aria-label="Update downloaded" />
        )}
        {text.wait && <p className="update-wait">{text.wait}</p>}
        {error && <p role="alert">{error}</p>}
        {text.actions.length > 0 && (
          <div className="actions">
            {text.actions.map((op, i) => (
              <button
                key={op}
                className={i === 0 ? "primary" : undefined}
                disabled={busy || (op === "update-install" && !!text.wait)}
                onClick={() => act(op)}
              >
                {actionLabel(op)}
              </button>
            ))}
          </div>
        )}
      </div>
      {children}
    </section>
  );
}

/** A calm line for an optional update that installs on Quit. */
export function UpdateReady({
  update,
  busy,
  act,
}: {
  update?: UpdateStatus;
  busy: boolean;
  act: (op: UpdateOp) => void;
}) {
  if (!update || update.required) return null;
  if (update.phase === "ready")
    return (
      <p className="update-ready">
        Bloop {update.version} is ready. It installs when you quit Bloop.{" "}
        <button disabled={busy} onClick={() => act("update-install")}>
          Restart now
        </button>
      </p>
    );
  if (update.phase === "failed")
    return (
      <p className="update-ready" role="status">
        {update.error}{" "}
        <button disabled={busy} onClick={() => act("update-check")}>
          Try again
        </button>
      </p>
    );
  return null;
}
