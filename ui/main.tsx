import changes from "./changes.json";
import { useState, useEffect, useRef, ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowDownToLine,
  ArrowUpFromLine,
  ArrowRightLeft,
  Check,
  Copy,
  File,
  Folder,
  FolderOpen,
  Inbox,
  Monitor,
  Pause,
  Play,
  Plus,
  Radio,
  Settings,
  Smartphone,
  Star,
  Clipboard,
  X,
  WifiOff,
  Ticket,
} from "lucide-react";
import "./tokens.css";
type Peer = { name: string; id: string };
type Presence = {
  state: "Checking" | "Reachable" | "Unreachable";
  route: string;
  rtt: number;
};
type Job = {
  id: string;
  file: string;
  peer: string;
  count: number;
  total: number;
  done: number;
  speed: number;
  route: string;
  rtt: number;
  state: string;
  error: string;
  path?: string;
  sending: boolean;
};
type Snapshot = {
  sharing: boolean;
  version: string;
  name: string;
  key: string;
  id: string;
  online: boolean;
  relayStatus: string;
  discovery: boolean;
  presence: Record<string, Presence>;
  warnings: string[];
  folder: string;
  peers: Peer[];
  args: string[];
  jobs: Job[];
  prefs: {
    groups?: Record<string, string[]>;
    alias?: string;
    last?: string;
    beam?: boolean;
    light: boolean;
    offline: boolean;
    trusted: string[];
    login: boolean;
    saved: Record<string, string>;
    labels?: Record<string, string>;
    pinned?: string[];
    colors?: Record<string, string>;
  };
};
type QR = { text: string; svg: string };
const cmd = <T,>(op: string, value = "", paths: string[] = []): Promise<T> =>
  invoke("command", { op, value, paths });
const size = (n: number) => {
  const i = Math.min(4, Math.floor(Math.log10(Math.max(n, 1)) / 3));
  return (
    (n / 1000 ** i).toFixed(i ? 1 : 0) + " " + ["B", "KB", "MB", "GB", "TB"][i]
  );
};
const safety = (id: string) =>
  id
    .slice(0, 16)
    .toUpperCase()
    .match(/.{1,4}/g)
    ?.join(" ") ?? "";
const basename = (s: string) => s.split(/[\\/]/).pop();
function IconButton({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button className="icon" title={label} aria-label={label} onClick={onClick}>
      {children}
    </button>
  );
}
function Modal({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      aria-label={title}
      ref={ref}
      onCancel={close}
      onClick={(e) => {
        if (e.target === ref.current) close();
      }}
    >
      <div className="sheet">
        <div className="line">
          <h2>{title}</h2>
          <IconButton label="Close" onClick={close}>
            <X />
          </IconButton>
        </div>
        {children}
      </div>
    </dialog>
  );
}
function App() {
  const [snap, set] = useState<Snapshot>(),
    [files, stage] = useState<string[]>([]),
    [error, fail] = useState(""),
    [busy, work] = useState(""),
    [drag, over] = useState(""),
    [modal, open] = useState(""),
    [qr, code] = useState<QR>(),
    [ticket, edit] = useState(""),
    [copied, copy] = useState(false);
  const [textDraft, setTextDraft] = useState(""),
    [historyOpen, setHistoryOpen] = useState(false),
    [copiedText, setCopiedText] = useState("");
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
  const latest = useRef(files);
  latest.current = files;
  const add = (paths: string[]) =>
    stage((prev) => Array.from(new Set([...prev, ...paths])));
  const native = isTauri();
  const report = (e: unknown) => fail(String(e));
  async function refresh() {
    const s = await cmd<Snapshot>("snapshot");
    set(s);
    if (s.args.length) {
      const tickets = s.args.filter((x) => /\.bloop$/i.test(x));
      add(s.args.filter((x) => !tickets.includes(x)));
      if (tickets.length === 1) {
        edit(await cmd<string>("ticket-file", tickets[0]));
        open("Receive ticket");
      } else if (tickets.length > 1)
        fail("Open one transfer ticket at a time.");
    }
    return s;
  }
  async function act(op: string, value = "") {
    fail("");
    try {
      await cmd(op, value);
      await refresh();
      return true;
    } catch (e) {
      report(e);
      return false;
    }
  }
  async function pick(kind: string) {
    try {
      const paths = await cmd<string[]>("pick", kind);
      add(paths);
      return paths;
    } catch (e) {
      report(e);
      return [];
    }
  }
  async function send(peer = "", paths = latest.current) {
    if (!paths.length) paths = await pick("files");
    if (!paths.length) return;
    work("Preparing files…");
    try {
      const q = await cmd<QR>("send", peer, paths);
      if (!peer) {
        code(q);
        open("Share ticket");
      }
      if (peer) stage((old) => old.filter((f) => !paths.includes(f)));
      await refresh();
    } catch (e) {
      report(e);
    } finally {
      work("");
    }
  }
  const [phoneInterfaces, setPhoneInterfaces] = useState<[string, string][]>(
    [],
  );
  const [phoneInterface, setPhoneInterface] = useState("");
  async function openPhone() {
    if (snap?.sharing) {
      await phone();
      return;
    }
    setPhoneInterface("");
    setPhoneInterfaces([]);
    open("Browser access");
    try {
      setPhoneInterfaces(await cmd<[string, string][]>("phone-interfaces"));
    } catch (e) {
      report(e);
    }
  }
  async function phone() {
    work("Starting local server…");
    try {
      code(
        await cmd<QR>(
          "phone",
          snap?.sharing ? "existing" : phoneInterface,
          files,
        ),
      );
      await refresh();
      open("Phone & browser");
    } catch (e) {
      report(e);
    } finally {
      work("");
    }
  }
  async function stageText() {
    if (!textDraft.trim()) return;
    try {
      const path = await cmd<string>("text", textDraft);
      add([path]);
      setTextDraft("");
      open("");
    } catch (e) {
      report(e);
    }
  }
  function close() {
    open("");
    code(undefined);
    copy(false);
    fail("");
  }
  useEffect(() => {
    if (!native) return;
    let timer: number,
      done = false,
      initialized = false;
    const poll = async () => {
      let delay = 1600;
      try {
        if (!initialized) {
          await cmd("init");
          initialized = true;
          fail("");
        }
        if (!document.hidden) {
          const s = await refresh();
          if (
            s.jobs.some((j) =>
              [
                "Transferring",
                "Request",
                "Paused",
                "Awaiting acceptance",
                "Connecting",
              ].includes(j.state),
            )
          )
            delay = 350;
        }
      } catch (e) {
        initialized = false;
        report(e);
      }
      if (!done && (!document.hidden || !initialized))
        timer = window.setTimeout(poll, delay);
    };
    const visibility = () => {
      clearTimeout(timer);
      if (!document.hidden) void poll();
    };
    document.addEventListener("visibilitychange", visibility);
    void poll();
    const listener = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "leave") {
        over("");
        return;
      }
      const peer = document
        .elementFromPoint(
          p.position.x / devicePixelRatio,
          p.position.y / devicePixelRatio,
        )
        ?.closest<HTMLElement>("[data-peer]")?.dataset.peer;
      if (p.type === "drop") {
        over("");
        if (peer) void send(peer, p.paths);
        else add(p.paths);
      } else over(peer || "window");
    });
    function paste(e: KeyboardEvent) {
      if (
        (e.ctrlKey || e.metaKey) &&
        e.key.toLowerCase() === "v" &&
        !(
          e.target instanceof HTMLInputElement ||
          e.target instanceof HTMLTextAreaElement
        ) &&
        !document.querySelector("dialog[open]")
      ) {
        e.preventDefault();
        cmd<string[]>("paste").then(add).catch(report);
      }
    }
    window.addEventListener("keydown", paste);
    return () => {
      done = true;
      document.removeEventListener("visibilitychange", visibility);
      clearTimeout(timer);
      void listener.then((stop) => stop());
      window.removeEventListener("keydown", paste);
    };
  }, []);
  const [query, search] = useState(""),
    [group, filter] = useState(""),
    [release, announce] = useState("");
  useEffect(() => {
    if (!snap?.version) return;
    const old = localStorage.getItem("installedVersion");
    if (old && old !== snap.version) announce(snap.version);
    localStorage.setItem("installedVersion", snap.version);
  }, [snap?.version]);
  const [deviceKey, setDeviceKey] = useState("");
  const [deviceReview, setDeviceReview] = useState<{
    id: string;
    safety: string;
  }>();
  const [copyingCode, setCopyingCode] = useState(false);
  async function copyDeviceCode() {
    setCopyingCode(true);
    try {
      const fresh = await cmd<string>("device-code");
      await cmd("copy", fresh);
      copy(true);
      await refresh();
    } catch (e) {
      report(e);
    } finally {
      setCopyingCode(false);
    }
  }
  async function reviewDevice() {
    fail("");
    try {
      setDeviceReview(
        await cmd<{ id: string; safety: string }>(
          "review-device",
          deviceKey.trim(),
        ),
      );
    } catch (e) {
      report(e);
    }
  }
  async function saveReviewedDevice() {
    if (await act("save", deviceKey.trim())) {
      setDeviceKey("");
      setDeviceReview(undefined);
    }
  }
  async function refreshNetwork() {
    try {
      await cmd("refresh-network");
      await refresh();
    } catch (e) {
      report(e);
    }
  }
  const prefs = snap?.prefs,
    nearby = snap?.peers ?? [],
    nearbyIds = new Set(nearby.map((p) => p.id)),
    peers = [
      ...nearby,
      ...Object.entries(prefs?.saved ?? {})
        .filter(([id]) => !nearbyIds.has(id))
        .map(([id, name]) => ({ id, name })),
    ],
    pinned = new Set(prefs?.pinned),
    orderedPeers = [...peers].sort(
      (a, b) => Number(pinned.has(b.id)) - Number(pinned.has(a.id)),
    ),
    jobs = snap?.jobs ?? [];
  const presenceLabel = (id: string) => {
    const status = snap?.presence?.[id];
    if (status?.state === "Reachable")
      return "Reachable" + (status.route ? " · " + status.route : "");
    if (status?.state === "Unreachable") return "Not reachable · Can queue";
    if (status?.state === "Checking") return "Checking connection…";
    return nearbyIds.has(id) ? "Discovered · Checking…" : "Not checked yet";
  };
  const groups = [
    ...new Map(
      Object.values(prefs?.groups ?? {})
        .flat()
        .map((g) => [g.toLowerCase(), g]),
    ).values(),
  ].sort((a, b) => a.localeCompare(b));
  const visible = orderedPeers.filter((p) => {
    const tags = prefs?.groups?.[p.id] ?? [];
    return (
      (!group || tags.some((g) => g.toLowerCase() === group)) &&
      [p.name, prefs?.labels?.[p.id], p.id, ...tags]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase())
    );
  });
  const last = prefs?.last;

  useEffect(() => {
    if (modal === "Phone & browser" && snap?.sharing === false) {
      open("");
      code(undefined);
    }
  }, [modal, snap?.sharing]);
  const warning = error && (
    <aside role="alert">
      <div>
        {error}
        <br />
        Your original files are safe. Check the selection and connection, then
        retry.
      </div>
      <IconButton label="Dismiss" onClick={() => fail("")}>
        <X />
      </IconButton>
    </aside>
  );
  const receive = async () => {
    try {
      await cmd("receive", ticket);
      edit("");
      close();
      await refresh();
    } catch (e) {
      report(e);
    }
  };
  return (
    <div className={prefs?.light ? "app light" : "app"}>
      {release && (
        <div className="updated">
          <details>
            <summary>
              Updated to v{release} · {changes.length}{" "}
              {changes.length === 1 ? "change" : "changes"}
            </summary>
            <ul>
              {changes.map((change) => (
                <li key={change}>{change}</li>
              ))}
            </ul>
          </details>
          <button
            onClick={() => announce("")}
            aria-label={`Dismiss update to ${release}`}
          >
            Dismiss
          </button>
        </div>
      )}
      <header>
        <div className="bar">
          <span className="wordmark">bloop</span>
          <div className="identity">
            <strong>{snap?.name || "Bloop"}</strong>
            <small>
              {snap ? (
                <>
                  <code>{snap.id}</code> · Safety ID
                </>
              ) : native ? (
                "Starting…"
              ) : (
                "Open in the desktop app"
              )}
            </small>
          </div>
          <button
            className="plain"
            title="View network status and connection options"
            onClick={() => open("Connection")}
          >
            {prefs?.offline ? (
              <WifiOff />
            ) : (
              <i className={snap?.online ? "" : "status-pending"} />
            )}
            {prefs?.offline
              ? "Direct only"
              : snap?.online
                ? "Relay ready"
                : snap
                  ? "Relay unavailable"
                  : "Starting"}
          </button>
          <span className="divider" />
          <button onClick={openPhone} disabled={!snap || !!busy}>
            <Smartphone />
            {snap?.sharing ? "Sharing with phone" : "Phone & browser"}
          </button>
          <IconButton label="Settings" onClick={() => open("Settings")}>
            <Settings />
          </IconButton>
        </div>
      </header>
      <main>
        {!modal && warning}
        {!snap && native && error && (
          <button
            onClick={() =>
              cmd("init")
                .then(refresh)
                .then(() => fail(""))
                .catch(report)
            }
          >
            Retry network startup
          </button>
        )}
        {snap?.warnings?.length ? (
          <aside role="status">{snap.warnings[0]}</aside>
        ) : null}
        {jobs
          .filter((j) => j.state === "Request")
          .map((j) => (
            <aside key={j.id}>
              <ArrowDownToLine />
              <div className="grow">
                <strong>{j.file}</strong>
                <small>
                  From <code>{safety(j.peer)}</code> · {j.count} files ·{" "}
                  <code>{size(j.total)}</code>
                </small>
              </div>
              <button onClick={() => act("decline", j.id)}>Decline</button>
              <button className="primary" onClick={() => act("accept", j.id)}>
                Accept
              </button>
            </aside>
          ))}
        <section className={"drop " + (drag ? "over" : "")}>
          {files.length ? (
            <>
              <div className="line">
                <h2>Ready to send · {files.length}</h2>
                <button className="plain" onClick={() => stage([])}>
                  Clear
                </button>
              </div>
              <div className="list">
                {files.map((f) => (
                  <div className="row" key={f}>
                    <File />
                    <span className="grow clip" title={f}>
                      {basename(f)}
                    </span>
                    <IconButton
                      label={"Remove " + basename(f)}
                      onClick={() => stage((old) => old.filter((x) => x !== f))}
                    >
                      <X />
                    </IconButton>
                  </div>
                ))}
              </div>
            </>
          ) : (
            <>
              <ArrowUpFromLine className="upload" />
              <h1>
                {drag
                  ? "Release to stage files"
                  : "Drop files, folders, or paste to send"}
              </h1>
              <p>
                Paste screenshots, text, or files with{" "}
                <kbd>{navigator.platform.includes("Mac") ? "⌘" : "Ctrl"}</kbd>{" "}
                <kbd>V</kbd>
              </p>
            </>
          )}
          <div className="actions">
            <button className="primary" onClick={() => pick("files")}>
              <Plus />
              Add files
            </button>
            <button onClick={() => pick("folders")}>
              <Folder />
              Add folder
            </button>
            <button onClick={() => open("Send text")}>
              <Clipboard />
              Write text
            </button>
          </div>
        </section>
        <section>
          <div className="line heading">
            <div className="actions">
              <h2>Send to</h2>
              <button onClick={() => open("Devices")}>
                <Plus /> Add device
              </button>
            </div>
            <div className="actions">
              <button disabled={!!busy} onClick={() => send()}>
                <Ticket />
                Share ticket
              </button>
              <button onClick={() => open("Receive ticket")}>
                <Ticket />
                Receive ticket
              </button>
            </div>
          </div>
          {(peers.length > 3 || groups.length > 0 || query || group) && (
            <div className="filters">
              <input
                type="search"
                placeholder="Find a device or group"
                aria-label="Find a device or group"
                value={query}
                onChange={(e) => search(e.target.value)}
              />
              <label className="group-filter">
                Group
                <select
                  aria-label="Filter by group"
                  value={group}
                  onChange={(e) => filter(e.target.value)}
                >
                  <option value="">All groups</option>
                  {groups.map((g) => (
                    <option key={g} value={g.toLowerCase()}>
                      {g}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          )}
          {peers.length && !visible.length ? (
            <button
              onClick={() => {
                search("");
                filter("");
              }}
            >
              No matches · Clear filters
            </button>
          ) : null}
          {peers.length ? (
            <div className="peers">
              {visible.map((p) => (
                <button
                  key={p.id}
                  className={`peer ${drag === p.id ? "over" : ""} ${prefs?.colors?.[p.id] ? `tone-${prefs.colors[p.id]}` : ""}`}
                  data-peer={p.id}
                  disabled={!!busy}
                  onClick={() => send(p.id)}
                >
                  {pinned.has(p.id) ? <Star /> : <Monitor />}
                  <span className="peer-info">
                    <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                    {!!prefs?.groups?.[p.id]?.length && (
                      <small>{prefs.groups[p.id].join(" · ")}</small>
                    )}
                    <small>
                      <code>{safety(p.id)}</code>
                    </small>
                    <small
                      className={
                        snap?.presence?.[p.id]?.state === "Reachable"
                          ? "reachable"
                          : ""
                      }
                    >
                      {presenceLabel(p.id)}
                    </small>
                  </span>
                </button>
              ))}
            </div>
          ) : (
            <div className="empty">
              <Radio />
              <div>
                <strong>No devices discovered yet</strong>
                <small>
                  Same Wi-Fi? Open Bloop on both computers. Different Wi-Fi or
                  campus network? Add a device code.
                </small>
                <button
                  className="device-empty-action"
                  onClick={() => open("Devices")}
                >
                  Add by device code
                </button>
              </div>
            </div>
          )}
        </section>
        <section className="transfers">
          <h2>Active transfers</h2>
          {busy && (
            <div className="empty" role="status">
              {busy}
            </div>
          )}
          {!busy &&
            !jobs.some(
              (j) =>
                !["Complete", "Canceled", "Failed", "Declined"].includes(
                  j.state,
                ) && j.state !== "Request",
            ) && (
              <div className="quiet">
                <Inbox />
                Nothing in progress
              </div>
            )}
          {jobs
            .filter(
              (j) =>
                j.state !== "Request" &&
                !["Complete", "Canceled", "Failed", "Declined"].includes(
                  j.state,
                ),
            )
            .map((j) => {
              const active = ["Transferring", "Paused"].includes(j.state),
                end = ["Complete", "Canceled", "Failed", "Declined"].includes(
                  j.state,
                );
              return (
                <article key={j.id}>
                  <div className="row">
                    {j.state === "Complete" ? (
                      <Check />
                    ) : j.sending ? (
                      <ArrowUpFromLine />
                    ) : (
                      <ArrowDownToLine />
                    )}
                    <div className="grow">
                      <strong className="clip">
                        {j.file || "Ticket"}
                        {j.count > 1 ? " · " + j.count + " files" : ""}
                      </strong>
                      <small>
                        {j.state === "Queued"
                          ? (j.error ? "Queued for " : "Connecting to ") +
                            (prefs?.labels?.[j.peer] ||
                              prefs?.saved[j.peer] ||
                              safety(j.peer)) +
                            " · Keep the original in place"
                          : j.state}{" "}
                        {j.total > 0 && (
                          <code>
                            {size(j.done)} / {size(j.total)}
                          </code>
                        )}{" "}
                        {(active || j.state === "Awaiting acceptance") &&
                          j.route && (
                            <>
                              {" "}
                              · {j.route} · {j.rtt} ms
                            </>
                          )}
                      </small>
                      {j.error && (
                        <small className="connection-hint">{j.error}</small>
                      )}
                    </div>
                    {active && j.state !== "Paused" && (
                      <div>
                        <code>{j.speed.toFixed(1)} MB/s</code>
                        <small>
                          {j.speed > 0
                            ? Math.ceil((j.total - j.done) / 1e6 / j.speed) +
                              " s left"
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
                            .catch(report)
                        }
                      >
                        <Ticket /> View ticket
                      </button>
                    )}
                    {!end && (
                      <IconButton
                        label="Cancel"
                        onClick={() => act("cancel", j.id)}
                      >
                        <X />
                      </IconButton>
                    )}
                    {j.path && j.state === "Complete" && (
                      <button onClick={() => act("reveal", j.id)}>
                        <FolderOpen />
                        Show in folder
                      </button>
                    )}
                  </div>
                  {active && <progress value={j.done} max={j.total || 1} />}
                  {j.state === "Failed" && (
                    <p>
                      {j.error}. Originals are safe. Check the destination and
                      retry the transfer.
                    </p>
                  )}
                </article>
              );
            })}
        </section>
        <section className="history">
          <button
            className="history-toggle"
            aria-expanded={historyOpen}
            onClick={() => setHistoryOpen(!historyOpen)}
          >
            <span>
              <Inbox /> Transfer history{" "}
              <small>
                {
                  jobs.filter((j) =>
                    ["Complete", "Canceled", "Failed", "Declined"].includes(
                      j.state,
                    ),
                  ).length
                }
              </small>
            </span>
            <span>{historyOpen ? "Hide" : "Show"}</span>
          </button>
          {historyOpen &&
            jobs
              .filter((j) =>
                ["Complete", "Canceled", "Failed", "Declined"].includes(
                  j.state,
                ),
              )
              .map((j) => (
                <article key={j.id}>
                  <div className="row">
                    {j.state === "Complete" ? <Check /> : <File />}
                    <div className="grow">
                      <strong className="clip">
                        {j.file || "Ticket"}
                        {j.count > 1 ? ` · ${j.count} files` : ""}
                      </strong>
                      <small>
                        {j.state} · {j.sending ? "Outgoing" : "Incoming"}{" "}
                        {j.total > 0 && <code>{size(j.total)}</code>}
                      </small>
                      {j.error && (
                        <small className="connection-hint">{j.error}</small>
                      )}
                    </div>
                    {j.path && j.state === "Complete" && (
                      <button onClick={() => act("reveal", j.id)}>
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
                            cmd("copy-text", j.id)
                              .then(() => setCopiedText(j.id))
                              .catch(report)
                          }
                        >
                          <Clipboard />{" "}
                          {copiedText === j.id ? "Copied" : "Copy text"}
                        </button>
                      )}
                  </div>
                </article>
              ))}
        </section>
      </main>
      {modal && (
        <Modal key={modal} title={modal} close={close}>
          {warning}
          {modal === "Browser access" && (
            <>
              <p>
                This connection uses unencrypted HTTP. Anyone with the link can
                upload files and download your staged files. Only start on
                trusted private Wi-Fi. Sharing stays on in the tray until you
                stop it, quit Bloop or reach 12 hours.
              </p>
              {phoneInterfaces.length > 0 && (
                <label className="phone-interface">
                  Network interface
                  <select
                    aria-label="Phone network interface"
                    value={phoneInterface}
                    onChange={(e) => setPhoneInterface(e.target.value)}
                  >
                    <option value="">
                      Automatic · {phoneInterfaces[0][1]}
                    </option>
                    {phoneInterfaces.map(([label, ip]) => (
                      <option key={ip} value={ip}>
                        {label} · {ip}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <small>
                Phone and computer must be on the same reachable private
                network. If the QR code cannot open, stop sharing and choose the
                hotspot or Wi-Fi interface.
              </small>
              <button className="wide" disabled={!!busy} onClick={phone}>
                {busy || "Start local session"}
              </button>
            </>
          )}
          {modal === "Connection" && (
            <>
              <div className="network-status">
                <div>
                  <strong>Internet relay</strong>
                  <small>
                    {prefs?.offline
                      ? "Disabled in direct-only mode"
                      : snap?.online
                        ? "Connected · encrypted fallback available"
                        : snap?.relayStatus ||
                          "Not connected · internet transfers may be unavailable"}
                  </small>
                </div>
                <div>
                  <strong>Nearby discovery</strong>
                  <small>
                    {snap?.discovery
                      ? "Listening on local networks"
                      : "Unavailable · use a device code"}
                  </small>
                </div>
                <div>
                  <strong>Devices</strong>
                  <small>
                    {
                      peers.filter(
                        (p) => snap?.presence?.[p.id]?.state === "Reachable",
                      ).length
                    }{" "}
                    reachable · {nearby.length} discovered locally
                  </small>
                </div>
              </div>
              <label>
                Direct only (no internet relays)
                <input
                  type="checkbox"
                  checked={!!prefs?.offline}
                  onChange={() => act("offline")}
                />
              </label>
              <p>
                Keep direct only off for eduroam, campus Wi-Fi and different
                networks. Some networks block discovery or direct connections;
                adding a device code lets Bloop use an encrypted relay when
                available.
              </p>
              <div className="actions">
                <button onClick={refreshNetwork}>Check connections</button>
                <button
                  onClick={() =>
                    cmd(
                      "copy",
                      JSON.stringify(
                        {
                          version: snap?.version,
                          platform: navigator.platform,
                          mode: prefs?.offline ? "direct only" : "automatic",
                          relay: snap?.relayStatus,
                          discoveryListening: snap?.discovery,
                          devices: peers.map((p) => ({
                            nearby: nearbyIds.has(p.id),
                            status: snap?.presence?.[p.id]?.state,
                            route: snap?.presence?.[p.id]?.route,
                          })),
                        },
                        null,
                        2,
                      ),
                    )
                      .then(() => copy(true))
                      .catch(report)
                  }
                >
                  {copied ? "Diagnostics copied" : "Copy diagnostics"}
                </button>
                <button className="primary" onClick={() => open("Devices")}>
                  Add or manage devices
                </button>
              </div>
              <small>
                Nearby discovery uses your local IP network, not Bluetooth. If
                no relay is available and the network blocks peer traffic,
                switch to a private hotspot or another network.
              </small>
            </>
          )}
          {modal === "Settings" && (
            <>
              <p>Save incoming files to</p>
              <button className="wide" onClick={() => act("folder")}>
                <Folder />
                <span className="clip">{snap?.folder}</span>
              </button>
              <label>
                Light appearance
                <input
                  type="checkbox"
                  checked={!!prefs?.light}
                  onChange={() => act("theme")}
                />
              </label>
              <label>
                Connection mode
                <button onClick={() => open("Connection")}>
                  {prefs?.offline ? "Direct only" : "Automatic"}
                </button>
              </label>
              <label>
                Start in tray at login
                <input
                  type="checkbox"
                  checked={!!prefs?.login}
                  onChange={() => act("login")}
                />
              </label>
              <form
                className="line"
                onSubmit={(e) => {
                  e.preventDefault();
                  void act(
                    "alias",
                    String(new FormData(e.currentTarget).get("alias")),
                  );
                }}
              >
                <input
                  name="alias"
                  aria-label="This computer’s nearby name"
                  maxLength={40}
                  defaultValue={prefs?.alias}
                  placeholder={snap?.name}
                />
                <button>Set nearby name</button>
              </form>
              <small>Shown on this network after restarting Bloop.</small>
              <label>
                Clipboard shortcut ·{" "}
                {navigator.platform.includes("Mac") ? "⌘" : "Ctrl"} + Shift + B
                <input
                  type="checkbox"
                  checked={!!prefs?.beam}
                  onChange={() => act("beam")}
                />
              </label>
              <small>
                On shortcut, send copied files, screenshots or text to{" "}
                {last
                  ? prefs?.labels?.[last] || prefs?.saved[last]
                  : "the last saved device you sent to"}
                . Images and text are saved locally first.
              </small>
              <button className="wide" onClick={() => open("Devices")}>
                Manage devices and groups
              </button>
            </>
          )}
          {modal === "Devices" && (
            <>
              <p>
                Open Bloop on both computers. For another Wi-Fi network or
                campus Wi-Fi, exchange device codes. Match the other computer’s
                safety ID before saving. Repeat on the other computer for
                two-way sending.
              </p>
              <small>
                This computer · <code>{snap?.id}</code>
              </small>
              <div className="pair-panel">
                <button
                  className="wide"
                  disabled={!snap || copyingCode}
                  onClick={copyDeviceCode}
                >
                  <Copy />{" "}
                  {copyingCode
                    ? "Getting current device code…"
                    : copied
                      ? "Device code copied"
                      : "Copy my device code"}
                </button>
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    void (deviceReview ? saveReviewedDevice() : reviewDevice());
                  }}
                >
                  <input
                    className="wide"
                    aria-label="Other computer’s device code"
                    placeholder="Paste the other computer’s device code"
                    value={deviceKey}
                    onChange={(e) => {
                      setDeviceKey(e.target.value);
                      setDeviceReview(undefined);
                    }}
                  />
                  {deviceReview && (
                    <div className="verify-device">
                      <strong>Compare on the other computer</strong>
                      <code>{deviceReview.safety}</code>
                      <small>Only save if all four groups match.</small>
                    </div>
                  )}
                  <button className="wide primary" disabled={!deviceKey.trim()}>
                    {deviceReview
                      ? "Safety ID matches · save"
                      : "Review device code"}
                  </button>
                </form>
              </div>
              <div className="line">
                <h3>Discovered and saved devices</h3>
                <button onClick={refreshNetwork}>Check connections</button>
              </div>
              {!peers.length && (
                <small>
                  No devices yet. Add a code above, or allow local network
                  access on both computers.
                </small>
              )}
              {orderedPeers.map((p) => (
                <div className="contact" key={p.id}>
                  <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                  <small>
                    <code>{safety(p.id)}</code> · {presenceLabel(p.id)}
                    {nearbyIds.has(p.id) ? " · Nearby discovery" : ""}
                  </small>
                  <div className="device-tools">
                    <button
                      title={pinned.has(p.id) ? "Unpin device" : "Pin device"}
                      onClick={() => act("pin", JSON.stringify({ id: p.id }))}
                    >
                      <Star fill={pinned.has(p.id) ? "currentColor" : "none"} />
                    </button>
                    <select
                      aria-label={`Color for ${p.name}`}
                      value={prefs?.colors?.[p.id] || "blue"}
                      onChange={(e) =>
                        act(
                          "color",
                          JSON.stringify({ id: p.id, color: e.target.value }),
                        )
                      }
                    >
                      <option value="blue">Blue</option>
                      <option value="violet">Violet</option>
                      <option value="green">Green</option>
                      <option value="orange">Orange</option>
                    </select>
                    <button
                      onClick={() =>
                        act(prefs?.saved[p.id] ? "forget" : "save", p.id)
                      }
                    >
                      {prefs?.saved[p.id] ? "Forget" : "Save"}
                    </button>
                  </div>
                  <form
                    key={JSON.stringify([
                      prefs?.labels?.[p.id],
                      prefs?.groups?.[p.id],
                    ])}
                    onSubmit={(e) => {
                      e.preventDefault();
                      const data = new FormData(e.currentTarget);
                      void act(
                        "label",
                        JSON.stringify({
                          id: p.id,
                          label: data.get("label"),
                          groups: data.get("groups"),
                        }),
                      );
                    }}
                  >
                    <input
                      name="label"
                      aria-label={`Name for ${p.name}`}
                      placeholder="Local name"
                      maxLength={48}
                      defaultValue={prefs?.labels?.[p.id]}
                    />
                    <small className="field-hint">
                      Groups filter the device list. Separate names with commas.
                    </small>
                    <textarea
                      rows={2}
                      name="groups"
                      aria-label={`Groups for ${p.name}`}
                      placeholder="Studio, Home"
                      defaultValue={prefs?.groups?.[p.id]?.join(", ")}
                    />
                    <button>Apply changes</button>
                  </form>
                </div>
              ))}
              <h3>Trusted devices</h3>
              <p>
                Automatically accept files from selected devices. Compare the
                safety ID first.
              </p>
              {Array.from(
                new Set([...peers.map((p) => p.id), ...(prefs?.trusted ?? [])]),
              ).map((id) => (
                <label key={id} title={id}>
                  {prefs?.labels?.[id] || peers.find((p) => p.id === id)?.name}{" "}
                  <code>{safety(id)}</code>
                  <input
                    type="checkbox"
                    checked={prefs?.trusted.includes(id)}
                    onChange={() => act("trust", id)}
                  />
                </label>
              ))}
              {!peers.length && !prefs?.trusted.length && (
                <small>No devices available</small>
              )}
            </>
          )}
          {modal === "Receive ticket" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void receive();
              }}
            >
              <p>Paste a ticket to review the files before accepting.</p>
              <textarea
                autoFocus
                aria-label="Transfer ticket"
                placeholder="bloop1-…"
                value={ticket}
                onChange={(e) => edit(e.target.value)}
              />
              <button className="primary wide" disabled={!ticket.trim()}>
                <ArrowRightLeft />
                Connect
              </button>
            </form>
          )}
          {modal === "Send text" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void stageText();
              }}
            >
              <p>
                Write a note. It will be sent as a plain text file the recipient
                can open or copy from.
              </p>
              <textarea
                autoFocus
                aria-label="Text to send"
                placeholder="Type or paste your text…"
                value={textDraft}
                onChange={(e) => setTextDraft(e.target.value)}
              />
              <button className="primary wide" disabled={!textDraft.trim()}>
                <ArrowUpFromLine /> Add text to send
              </button>
            </form>
          )}
          {qr && (
            <>
              <p>
                {modal === "Phone & browser"
                  ? "Scan on the same Wi-Fi. This unencrypted session shares the original selection, even with this window closed. Keep the computer awake. Stop sharing to change files."
                  : "Paste this private ticket into Receive ticket in Bloop on a computer. Never search it. For iPhone or Android, use Phone & browser instead."}
              </p>
              {modal === "Phone & browser" && (
                <button className="wide" onClick={() => act("stop")}>
                  Stop sharing
                </button>
              )}
              {modal === "Phone & browser" && (
                <div
                  className="qr"
                  dangerouslySetInnerHTML={{ __html: qr.svg }}
                />
              )}
              <input
                aria-label="Share address"
                readOnly
                value={qr.text}
                onFocus={(e) => e.target.select()}
              />
              <button
                className="wide primary"
                onClick={() =>
                  cmd("copy", qr.text)
                    .then(() => copy(true))
                    .catch(report)
                }
              >
                {copied ? <Check /> : <Copy />}
                {copied
                  ? "Copied"
                  : "Copy " + (modal === "Share ticket" ? "ticket" : "link")}
              </button>
            </>
          )}
        </Modal>
      )}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
