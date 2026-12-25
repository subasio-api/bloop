import changes from "./changes.json";
import { Fragment, useState, useEffect, useRef, ReactNode } from "react";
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
import { People, safety, size, type PeopleView } from "./people-view";
import { expiryText, heldExpiresAt } from "./people-rules";
import { HeldCard, RequestCard, type Thumb } from "./request-cards";
import { QuickNote, Thread, type Reply } from "./history-thread";
import { SendAgain, missingNotice } from "./send-again";
import { FileList, routeText, who } from "./history-entry";
import { routeLabel, slowRouteHint } from "./route";
import { HistoryEmpty } from "./history-empty";
import { HoldAndRelay, Modules, relayAllowlist } from "./settings-panel";
import {
  UpdateGate,
  UpdateReady,
  blocksWorkspace,
  type UpdateOp,
  type UpdateStatus,
} from "./update-gate";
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
  stalled: boolean;
  failed: number;
  notes: string[];
  retry: boolean;
  programs: number;
  message: string;
  at: number;
  files?: [string, number][];
  /** What was picked to send, as paths on this computer. */
  sources?: string[];
  /** Where each received file was saved, as paths on this computer. */
  received?: string[];
  /** Sender previews by position in `files`. */
  previews?: Record<string, Thumb>;
  /** The files wait in the receiver's holding area. */
  held?: boolean;
  /** The transfer's manifest id, which replies name. */
  transfer?: string;
  /** Replies from both sides, oldest first. */
  replies?: Reply[];
};
/** A transfer kept in the holding area while nobody answered. */
type Held = {
  id: string;
  peer: string;
  heldAt: number;
  /** The sender's keep-for hint in ms; 0 or missing means none. */
  expiryHint?: number;
  message: string;
  total: number;
  count: number;
  /** `entry` is the file's position in the transfer, which saving takes. */
  files: { entry: number; name: string; size: number; thumb?: Thumb }[];
};
type Snapshot = {
  /** The updater; `required` blocks sending and pairing until installed. */
  update?: UpdateStatus;
  sharing: boolean;
  version: string;
  name: string;
  key: string;
  id: string;
  online: boolean;
  relayStatus: string;
  /** This build's own relays; empty means the public relay only. */
  relays?: string[];
  /** The relay this computer waits on: "own", "fallback", "public", "none". */
  home?: string;
  discovery: boolean;
  presence: Record<string, Presence>;
  warnings: string[];
  folder: string;
  peers: Peer[];
  args: string[];
  jobs: Job[];
  history: Job[];
  held?: Held[];
  pairing: { code: string; peer: string | null; error: string } | null;
  preparing: { done: number; total: number } | null;
  people?: PeopleView;
  prefs: {
    blocked?: Record<string, string>;
    known_only?: boolean;
    no_history?: boolean;
    groups?: Record<string, string[]>;
    alias?: string;
    last?: string;
    beam?: boolean;
    light: boolean;
    system_theme?: boolean;
    offline: boolean;
    trusted: string[];
    login: boolean;
    saved: Record<string, string>;
    labels?: Record<string, string>;
    pinned?: string[];
    colors?: Record<string, string>;
    phones?: string[];
    hold_after_secs?: number;
    /** The personal relay chosen in Settings; empty uses this build's list. */
    relay?: string;
  };
};
type QR = { text: string; svg: string };
const cmd = <T,>(op: string, value = "", paths: string[] = []): Promise<T> =>
  invoke("command", { op, value, paths });
const ended = (j: Job) =>
  ["Complete", "Held", "Canceled", "Failed", "Declined"].includes(j.state);
const timeLeft = (seconds: number) => {
  if (seconds < 60) return "Less than a minute left";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `About ${minutes} min left`;
  const hours = Math.floor(minutes / 60);
  if (hours >= 48) return "More than 2 days left";
  return `About ${hours} h${minutes % 60 ? ` ${minutes % 60} min` : ""} left`;
};
const day = (at: number) => {
  const date = new Date(at),
    yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);
  if (date.toDateString() === new Date().toDateString()) return "Today";
  if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
  return date.toLocaleDateString(undefined, {
    weekday: "long",
    day: "numeric",
    month: "long",
  });
};
const clock = (at: number) =>
  new Date(at).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
/** Say what went wrong and what to do. Messages already written for people pass through. */
const explain = (e: unknown, op = "") => {
  const text = String(e).replace(/^Error: /, "");
  if (/clipboard/i.test(text) && !text.includes("."))
    return "There is nothing on the clipboard that Bloop can send.";
  if (
    (op === "receive" || op === "ticket-file") &&
    !/other computer/i.test(text)
  )
    return "That ticket is not complete. Copy the whole ticket and paste it again.";
  if (op === "review-device" && !/other computer/i.test(text))
    return "That device code is not complete. Copy it again on the other computer.";
  return /[.!?]$/.test(text) ? text : `${text}.`;
};
// The last choice, so the first frame already has the right colors.
const systemLight = matchMedia("(prefers-color-scheme: light)");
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
  const [message, setMessage] = useState("");
  /** Reply drafts by history entry, and the entry whose reply is on its way. */
  const [replyDrafts, setReplyDrafts] = useState<Record<number, string>>({}),
    [replying, setReplying] = useState<number | null>(null);
  /** Reply drafts on request and held cards, and the card whose reply is on its way. */
  const [cardDrafts, setCardDrafts] = useState<Record<string, string>>({}),
    [cardReplying, setCardReplying] = useState<string | null>(null);
  const [noteTo, setNoteTo] = useState(""),
    [noteDraft, setNoteDraft] = useState(""),
    [noting, setNoting] = useState(false),
    [againing, setAgaining] = useState(false);
  /** Files unticked in each open request, by position. All start ticked. */
  const [unticked, setUnticked] = useState<Record<string, number[]>>({});
  const latestMessage = useRef(message);
  latestMessage.current = message;
  const [sizes, setSizes] = useState<Record<string, number | null>>({});
  useEffect(() => {
    if (!files.length) return;
    cmd<[string, number | null][]>("measure", "", files)
      .then((all) => setSizes(Object.fromEntries(all)))
      .catch(() => {});
  }, [files]);
  const [systemIsLight, setSystemIsLight] = useState(systemLight.matches);
  useEffect(() => {
    const follow = () => setSystemIsLight(systemLight.matches);
    systemLight.addEventListener("change", follow);
    return () => systemLight.removeEventListener("change", follow);
  }, []);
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
  const report = (e: unknown, op = "") => fail(explain(e, op));
  async function refresh() {
    const s = await cmd<Snapshot>("snapshot");
    set(s);
    if (s.args.length) {
      const tickets = s.args.filter((x) => /\.bloop$/i.test(x));
      add(s.args.filter((x) => !tickets.includes(x)));
      if (tickets.length === 1) {
        try {
          edit(await cmd<string>("ticket-file", tickets[0]));
          open("Receive ticket");
        } catch (e) {
          report(e, "ticket-file");
        }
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
  const [updating, setUpdating] = useState(false);
  /** Install, retry or fetch the update by hand; the status comes back in the snapshot. */
  async function updateAct(op: UpdateOp) {
    fail("");
    setUpdating(true);
    try {
      await cmd(op);
    } catch (e) {
      report(e);
    } finally {
      setUpdating(false);
      await refresh().catch(() => {});
    }
  }
  /** Send a reply from a history entry; its draft clears once delivered. */
  async function reply(op: string, value: string) {
    const { at } = JSON.parse(value) as { at: number };
    setReplying(at);
    if (await act(op, value)) setReplyDrafts((d) => ({ ...d, [at]: "" }));
    setReplying(null);
  }
  /** Send a reply from a request or held card, keyed by the card. */
  async function replyFrom(key: string, op: string, value: string) {
    setCardReplying(key);
    if (await act(op, value)) setCardDrafts((d) => ({ ...d, [key]: "" }));
    setCardReplying(null);
  }
  /** The inline Reply field of a request or held card. */
  const cardReply = (key: string) => ({
    draft: cardDrafts[key] ?? "",
    edit: (text: string) => setCardDrafts((d) => ({ ...d, [key]: text })),
    sending: cardReplying === key,
    act: (op: string, value: string) => replyFrom(key, op, value),
  });
  async function quickNote(op: string, value: string) {
    setNoting(true);
    if (await act(op, value)) setNoteDraft("");
    setNoting(false);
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
      const q = await cmd<QR>(
        "send",
        peer + "\n" + latestMessage.current,
        paths,
      );
      setMessage("");
      if (!peer) {
        code(q);
        open("Share ticket");
      }
      if (peer) stage((old) => old.filter((f) => !paths.includes(f)));
      await refresh();
    } catch (e) {
      if (!String(e).includes("Preparing canceled")) report(e);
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
    // Leaving the pairing screen ends its code.
    if (modal === "Connect a phone") void act("pair-end");
    open("Phone without internet");
    try {
      setPhoneInterfaces(await cmd<[string, string][]>("phone-interfaces"));
    } catch (e) {
      report(e);
    }
  }
  // The web app's permanent address is fixed at build time; null while loading.
  const [phoneApp, setPhoneApp] = useState<{
    configured: boolean;
    text?: string;
    svg?: string;
  } | null>(null);
  async function openConnectPhone() {
    if (snap?.sharing) {
      await phone();
      return;
    }
    setPhoneApp(null);
    open("Connect a phone");
    // The code is the same one a computer would show, and ends with this window.
    if (await act("pair-show")) {
      try {
        setPhoneApp(await cmd("phone-app"));
      } catch (e) {
        setPhoneApp({ configured: false });
        report(e);
      }
    } else {
      setPhoneApp({ configured: false });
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
    if (modal === "Connect a device" || modal === "Connect a phone")
      void act("pair-end");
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
            s.preparing ||
            s.pairing?.code ||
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
        cmd<string[]>("paste")
          .then(add)
          .catch((e) => report(e));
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
  const [pairCode, setPairCode] = useState("");
  const [joining, setJoining] = useState(false);
  async function pairWith() {
    fail("");
    setJoining(true);
    try {
      await cmd("pair-join", pairCode.trim());
      setPairCode("");
      await refresh();
    } catch (e) {
      report(e);
    } finally {
      setJoining(false);
    }
  }
  async function finishPairing(own: boolean) {
    const id = snap?.pairing?.peer;
    // Only this screen knows it was a phone; the device does not say.
    if (id && modal === "Connect a phone" && !prefs?.phones?.includes(id))
      await act("phone-mark", JSON.stringify({ id, phone: true }));
    if (id && own !== !!prefs?.trusted.includes(id)) await act("trust", id);
    if (await act("pair-end")) close();
  }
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
      report(e, "review-device");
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
    nearby = (snap?.peers ?? []).filter((p) => !snap?.prefs.blocked?.[p.id]),
    nearbyIds = new Set(nearby.map((p) => p.id)),
    peers = [
      ...nearby,
      ...Object.entries(prefs?.saved ?? {})
        .filter(([id]) => !nearbyIds.has(id))
        .map(([id, name]) => ({ id, name })),
    ],
    pinned = new Set(prefs?.pinned),
    phoneIds = new Set(prefs?.phones),
    orderedPeers = [...peers].sort(
      (a, b) => Number(pinned.has(b.id)) - Number(pinned.has(a.id)),
    ),
    jobs = (snap?.jobs ?? []).filter((j) => !ended(j)),
    moving = jobs.filter((j) => j.state !== "Request"),
    history = [...(snap?.history ?? [])].reverse();
  const presenceLabel = (id: string) => {
    const status = snap?.presence?.[id];
    if (status?.state === "Reachable")
      return "Reachable" + (status.route ? " · " + routeLabel(status.route) : "");
    if (status?.state === "Unreachable") return "Not reachable · Can queue";
    if (status?.state === "Checking") return "Checking connection…";
    return nearbyIds.has(id) ? "Discovered · Checking…" : "Not checked yet";
  };
  const deviceName = (id: string) =>
    prefs?.labels?.[id] ||
    prefs?.saved[id] ||
    // Anyone can pick any name, so never show it as if it were saved.
    (nearby.find((p) => p.id === id) &&
      `“${nearby.find((p) => p.id === id)?.name}” (not saved)`) ||
    (id.length < 20 ? id : `Unknown device ${safety(id)}`);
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
  const personDevice = (id: string) =>
    who(id, deviceName(id), snap?.people?.people);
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
  const theme = !prefs
    ? localStorage.getItem("theme") || "system"
    : prefs.system_theme
      ? "system"
      : prefs.light
        ? "light"
        : "dark";
  useEffect(() => {
    if (prefs) localStorage.setItem("theme", theme);
  }, [prefs, theme]);
  const light = theme === "system" ? systemIsLight : theme === "light";
  const retryable = new Set(
    (snap?.jobs ?? []).filter((j) => j.retry).map((j) => j.id),
  );

  useEffect(() => {
    if (modal === "Phone & browser" && snap?.sharing === false) {
      open("");
      code(undefined);
    }
  }, [modal, snap?.sharing]);
  const warning = error && (
    <aside role="alert">
      <div>{error}</div>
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
      report(e, "receive");
    }
  };
  const update = snap?.update,
    gated = blocksWorkspace(update),
    // The transfers an install would cut off; it waits for them.
    running = (snap?.jobs ?? []).filter((j) =>
      ["Transferring", "Paused", "Reconnecting"].includes(j.state),
    ).length;
  // A dialog sits above everything, so none stays open over the update.
  useEffect(() => {
    if (gated) open("");
  }, [gated]);
  if (gated)
    return (
      <div className={light ? "app light" : "app"}>
        <UpdateGate
          update={update}
          transfers={running}
          sharing={!!snap?.sharing}
          busy={updating}
          act={updateAct}
          error={error}
        />
      </div>
    );
  return (
    <div className={light ? "app light" : "app"}>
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
            {!snap && (
              <small>{native ? "Starting…" : "Open in the desktop app"}</small>
            )}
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
              ? "Internet help off"
              : snap?.online
                ? "Ready"
                : snap
                  ? "Nearby only"
                  : "Starting"}
          </button>
          <span className="divider" />
          <button onClick={openConnectPhone} disabled={!snap || !!busy}>
            <Smartphone />
            {snap?.sharing ? "Sharing with phone" : "Connect a phone"}
          </button>
          <IconButton label="Settings" onClick={() => open("Settings")}>
            <Settings />
          </IconButton>
        </div>
      </header>
      <main>
        {!modal && warning}
        <UpdateReady update={update} busy={updating} act={updateAct} />
        {!snap && native && error && (
          <button
            onClick={() =>
              cmd("init")
                .then(refresh)
                .then(() => fail(""))
                .catch((e) => report(e))
            }
          >
            Retry network startup
          </button>
        )}
        {snap?.warnings?.length ? (
          <aside role="status">
            {snap.warnings.map((w, i) => (
              <p key={i}>{w}</p>
            ))}
          </aside>
        ) : null}
        {jobs
          .filter((j) => j.state === "Request")
          .map((j) => {
            const off = unticked[j.id] ?? [];
            const toggle = (k: number) =>
              setUnticked((all) => {
                const now = all[j.id] ?? [];
                return {
                  ...all,
                  [j.id]: now.includes(k)
                    ? now.filter((x) => x !== k)
                    : [...now, k],
                };
              });
            return (
              <RequestCard
                key={j.id}
                job={j}
                who={deviceName(j.peer)}
                canBlock={!prefs?.saved[j.peer]}
                off={off}
                toggle={toggle}
                act={act}
                reply={cardReply("req-" + j.id)}
              />
            );
          })}
        {snap?.held?.length ? (
          <section className="ready" aria-label="Ready to accept">
            <h2>Ready to accept · {snap.held.length}</h2>
            {snap.held.map((h) => {
              const key = "held-" + h.id;
              const off = unticked[key] ?? [];
              const toggle = (entry: number) =>
                setUnticked((all) => {
                  const now = all[key] ?? [];
                  return {
                    ...all,
                    [key]: now.includes(entry)
                      ? now.filter((x) => x !== entry)
                      : [...now, entry],
                  };
                });
              return (
                <HeldCard
                  key={key}
                  held={h}
                  who={deviceName(h.peer)}
                  when={`${day(h.heldAt)}, ${clock(h.heldAt)}`}
                  expires={expiryText(
                    heldExpiresAt(
                      h.heldAt,
                      h.expiryHint,
                      snap.people?.people.find((p) =>
                        p.devices.some((d) => d.key === h.peer),
                      )?.hold_expiry_ms,
                    ),
                    Date.now(),
                  )}
                  off={off}
                  toggle={toggle}
                  act={act}
                  reply={cardReply(key)}
                />
              );
            })}
          </section>
        ) : null}
        <section className={"drop " + (drag ? "over" : "")}>
          {files.length ? (
            <>
              <div className="line">
                <h2>Ready to send · {files.length}</h2>
                <button
                  className="plain"
                  onClick={() => {
                    stage([]);
                    setMessage("");
                  }}
                >
                  Clear
                </button>
              </div>
              <div className="list">
                {files.map((f) => (
                  <div className="row" key={f}>
                    {sizes[f] === null ? <Folder /> : <File />}
                    <span className="grow clip" title={f}>
                      {basename(f)}
                    </span>
                    {typeof sizes[f] === "number" && (
                      <code>{size(sizes[f])}</code>
                    )}
                    <IconButton
                      label={"Remove " + basename(f)}
                      onClick={() => stage((old) => old.filter((x) => x !== f))}
                    >
                      <X />
                    </IconButton>
                  </div>
                ))}
              </div>
              <input
                className="wide"
                aria-label="Message to send with the files"
                placeholder="Add a message (optional)"
                maxLength={1000}
                value={message}
                onChange={(e) => setMessage(e.target.value)}
              />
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
              {peers.length > 0 && (
                <button onClick={() => open("Connect a device")}>
                  <Plus /> Connect a device
                </button>
              )}
              {peers.length > 0 && (
                <button className="plain" onClick={() => open("Devices")}>
                  Manage
                </button>
              )}
            </div>
          </div>
          {(peers.length > 3 || query || group) && (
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
                  {phoneIds.has(p.id) ? (
                    <Smartphone aria-label="Phone" />
                  ) : pinned.has(p.id) ? (
                    <Star />
                  ) : (
                    <Monitor />
                  )}
                  <span className="peer-info">
                    <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                    {!!prefs?.groups?.[p.id]?.length && (
                      <small>{prefs.groups[p.id].join(" · ")}</small>
                    )}
                    {!prefs?.saved[p.id] && (
                      <small>
                        Not saved · <code>{safety(p.id)}</code>
                      </small>
                    )}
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
                  campus network? Connect with a short code.
                </small>
                <button
                  className="device-empty-action"
                  onClick={() => open("Connect a device")}
                >
                  Connect a device
                </button>
              </div>
            </div>
          )}
        </section>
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
                    </div>
                    {/* A changed file needs a new selection; retrying the old one cannot work. */}
                    {retryable.has(j.id) &&
                      j.state !== "Complete" &&
                      !j.error.includes("Select it again") && (
                        <button onClick={() => act("retry", j.id)}>
                          Retry
                        </button>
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
      </main>
      {modal && (
        <Modal key={modal} title={modal} close={close}>
          {warning}
          {modal === "Phone without internet" && (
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
                  <strong>Internet help</strong>
                  <small>
                    {prefs?.offline
                      ? "Turned off"
                      : snap?.online
                        ? "Connected · used when devices can’t reach each other directly, always encrypted"
                        : snap?.relayStatus ||
                          "Not connected · internet transfers may be unavailable"}
                  </small>
                </div>
                <div>
                  <strong>Nearby discovery</strong>
                  <small>
                    {snap?.discovery
                      ? "Listening on local networks"
                      : "Unavailable · connect with a code"}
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
                Never use internet help
                <input
                  type="checkbox"
                  checked={!!prefs?.offline}
                  onChange={() => act("offline")}
                />
              </label>
              <p>
                Keep this off for eduroam, campus Wi-Fi and different networks.
                Some networks block discovery or direct connections; adding a
                device with a code lets Bloop use encrypted internet help.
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
                      .catch((e) => report(e))
                  }
                >
                  {copied ? "Diagnostics copied" : "Copy diagnostics"}
                </button>
                <button className="primary" onClick={() => open("Devices")}>
                  Manage devices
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
                Appearance
                <select
                  value={theme}
                  onChange={(e) => act("theme", e.target.value)}
                >
                  <option value="system">Same as computer</option>
                  <option value="light">Light</option>
                  <option value="dark">Dark</option>
                </select>
              </label>
              <label>
                Only saved devices can send to me
                <input
                  type="checkbox"
                  checked={!!prefs?.known_only}
                  onChange={() => act("known-only")}
                />
              </label>
              <label>
                Keep transfer history
                <input
                  type="checkbox"
                  checked={!prefs?.no_history}
                  onChange={() => act("keep-history")}
                />
              </label>
              <label>
                Connection
                <button onClick={() => open("Connection")}>
                  {prefs?.offline ? "Without internet help" : "Automatic"}
                </button>
              </label>
              <HoldAndRelay
                holdAfter={prefs?.hold_after_secs}
                total={snap?.people?.hold_total}
                relays={snap?.relays}
                home={snap?.home}
                offline={!!prefs?.offline}
                chosen={prefs?.relay ?? ""}
                setRelay={(address) => act("relay", address)}
                setWait={(secs) => act("hold-after", String(secs))}
                setTotal={(action) => act("people", JSON.stringify(action))}
                access={relayAllowlist(
                  snap ? { id: snap.id, name: snap.name } : undefined,
                  snap?.peers,
                  snap?.people?.people.flatMap((p) => p.outdated_keys ?? []),
                )}
                accessCopied={copiedText === "relay-access"}
                copyAccess={(text) =>
                  cmd("copy", text)
                    .then(() => setCopiedText("relay-access"))
                    .catch((e) => report(e))
                }
              />
              <Modules />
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
                Manage devices
              </button>
            </>
          )}
          {modal === "Connect a phone" && !snap?.pairing?.peer && (
            <>
              <ol className="phone-steps">
                <li>
                  On the phone, open {phoneApp?.text ?? "the Bloop web address"}{" "}
                  and add it to the Home Screen.
                </li>
                <li>Open Bloop there and type the code shown below.</li>
              </ol>
              <div className="pair-panel phone-connect">
                {phoneApp?.configured && phoneApp.svg ? (
                  <div
                    className="qr"
                    role="img"
                    aria-label={"QR code for " + phoneApp.text}
                    dangerouslySetInnerHTML={{ __html: phoneApp.svg }}
                  />
                ) : (
                  phoneApp && (
                    <small className="caution">
                      This build has no phone web address set, so there is no QR
                      code. Pairing needs it; use Phone without internet below.
                    </small>
                  )
                )}
                {snap?.pairing?.code && !snap.pairing.error ? (
                  <div role="status">
                    <small>Type this on the phone</small>
                    <output className="pair-code">{snap.pairing.code}</output>
                    <small>
                      Works once, for 10 minutes, while this window is open. The
                      code is never part of the web address.
                    </small>
                    <small data-safety>
                      The phone then shows this computer's safety ID. It must
                      read <code>{safety(snap.id)}</code>.
                    </small>
                  </div>
                ) : (
                  <>
                    {snap?.pairing?.error && (
                      <small className="caution">{snap.pairing.error}</small>
                    )}
                    <button
                      className="wide"
                      disabled={!snap}
                      onClick={() => act("pair-show")}
                    >
                      {snap?.pairing?.error ? "Make a new code" : "Show a code"}
                    </button>
                  </>
                )}
              </div>
              <details className="older">
                <summary>Phone without internet</summary>
                <p>
                  Uses a local unencrypted link on the same Wi-Fi. Only for
                  when the phone cannot reach the internet.
                </p>
                <button
                  className="wide"
                  disabled={!!busy}
                  onClick={() => void openPhone()}
                >
                  Set up a local link
                </button>
              </details>
            </>
          )}
          {(modal === "Connect a device" || modal === "Connect a phone") &&
            snap?.pairing?.peer && (
              <>
                <p>
                  <Check /> Connected to{" "}
                  <strong>{deviceName(snap.pairing.peer)}</strong>. You can now
                  send to each other.
                </p>
                {modal === "Connect a phone" && (
                  <p data-safety>
                    On the phone, tap <b>They match</b> only if it shows{" "}
                    <code>{safety(snap.id)}</code>.
                  </p>
                )}
                <h3>Is it your own device?</h3>
                <p>Files from your own devices can arrive without asking.</p>
                <button className="wide" onClick={() => finishPairing(true)}>
                  Yes, it’s mine
                </button>
                <button
                  className="wide primary"
                  onClick={() => finishPairing(false)}
                >
                  No, ask me each time
                </button>
              </>
            )}
          {modal === "Connect a device" && !snap?.pairing?.peer && (
              <>
                <p>
                  One computer shows a code, the other types it. Read it aloud
                  or send it privately. It works on any network.
                </p>
                <div className="pair-panel">
                  {snap?.pairing?.code && !snap.pairing.error ? (
                    <div role="status">
                      <small>Type this on the other computer</small>
                      <output className="pair-code">{snap.pairing.code}</output>
                      <small>
                        Works once, for 10 minutes, while this window is open.
                      </small>
                    </div>
                  ) : (
                    <>
                      {snap?.pairing?.error && (
                        <small className="caution">{snap.pairing.error}</small>
                      )}
                      <button
                        className="wide"
                        disabled={!snap || joining}
                        onClick={() => act("pair-show")}
                      >
                        {snap?.pairing?.error
                          ? "Make a new code"
                          : "Show a code"}
                      </button>
                    </>
                  )}
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      void pairWith();
                    }}
                  >
                    <input
                      className="wide"
                      aria-label="Code from the other computer"
                      placeholder="Or type the other computer’s code"
                      autoCapitalize="none"
                      autoComplete="off"
                      spellCheck={false}
                      value={pairCode}
                      onChange={(e) => setPairCode(e.target.value)}
                    />
                    <button
                      className="wide primary"
                      disabled={joining || !pairCode.trim()}
                    >
                      {joining ? "Looking for it…" : "Connect"}
                    </button>
                  </form>
                </div>
                <details className="older">
                  <summary>Send once, without connecting</summary>
                  <p>
                    A ticket carries one transfer. Anyone who has it can take
                    the files, so send it privately.
                  </p>
                  <div className="actions">
                    <button disabled={!!busy} onClick={() => send()}>
                      <Ticket />
                      {files.length
                        ? "Share a ticket"
                        : "Choose files to share"}
                    </button>
                    <button onClick={() => open("Receive ticket")}>
                      <Ticket />
                      Use a ticket
                    </button>
                  </div>
                </details>
              </>
          )}
          {modal === "Devices" && (
            <>
              <button
                className="wide primary"
                onClick={() => open("Connect a device")}
              >
                <Plus /> Connect a device
              </button>
              {snap?.people && (
                <People
                  view={snap.people}
                  presence={snap.presence}
                  change={(action) => act("people", JSON.stringify(action))}
                />
              )}
              <div className="line">
                <h3>Nearby and saved devices</h3>
                <button onClick={refreshNetwork}>Check connections</button>
              </div>
              {!peers.length && (
                <small>
                  No devices yet. Connect one above, or allow local network
                  access on both computers.
                </small>
              )}
              {orderedPeers.map((p) => (
                <div className="contact" key={p.id}>
                  <div className="line">
                    <div className="grow">
                      <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                      <small>
                        <code>{safety(p.id)}</code> · {presenceLabel(p.id)}
                      </small>
                    </div>
                    {!prefs?.saved[p.id] && (
                      <button onClick={() => act("save", p.id)}>Save</button>
                    )}
                  </div>
                  {(prefs?.saved[p.id] || prefs?.trusted.includes(p.id)) && (
                    <label>
                      Accept files automatically
                      <input
                        type="checkbox"
                        checked={!!prefs?.trusted.includes(p.id)}
                        onChange={() => act("trust", p.id)}
                      />
                    </label>
                  )}
                  <details>
                    <summary>More</summary>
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
                        placeholder="Your name for it"
                        maxLength={48}
                        defaultValue={prefs?.labels?.[p.id]}
                      />
                      <input
                        name="groups"
                        aria-label={`Groups for ${p.name}`}
                        placeholder="Groups, such as Studio, Home"
                        defaultValue={prefs?.groups?.[p.id]?.join(", ")}
                      />
                      <button>Apply</button>
                    </form>
                    <div className="device-tools">
                      <button
                        onClick={() => act("pin", JSON.stringify({ id: p.id }))}
                      >
                        <Star
                          fill={pinned.has(p.id) ? "currentColor" : "none"}
                        />
                        {pinned.has(p.id) ? "Unpin" : "Pin"}
                      </button>
                      <button
                        onClick={() =>
                          act(
                            "phone-mark",
                            JSON.stringify({
                              id: p.id,
                              phone: !phoneIds.has(p.id),
                            }),
                          )
                        }
                      >
                        <Smartphone />
                        {phoneIds.has(p.id) ? "Not a phone" : "It’s a phone"}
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
                      {prefs?.saved[p.id] && (
                        <button onClick={() => act("forget", p.id)}>
                          Forget
                        </button>
                      )}
                      <button onClick={() => act("block", p.id)}>Block</button>
                    </div>
                  </details>
                </div>
              ))}
              {(prefs?.trusted ?? [])
                .filter((id) => !peers.some((p) => p.id === id))
                .map((id) => (
                  <label key={id}>
                    <span>
                      Accepts automatically from <code>{safety(id)}</code>
                    </span>
                    <input
                      type="checkbox"
                      checked
                      onChange={() => act("trust", id)}
                    />
                  </label>
                ))}
              <details className="older">
                <summary>Connect to an older version of Bloop</summary>
                <small>
                  Exchange device codes, then compare safety IDs. This computer:{" "}
                  <code>{snap?.id}</code>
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
                      void (deviceReview
                        ? saveReviewedDevice()
                        : reviewDevice());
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
                    <button
                      className="wide primary"
                      disabled={!deviceKey.trim()}
                    >
                      {deviceReview
                        ? "Safety ID matches · save"
                        : "Review device code"}
                    </button>
                  </form>
                </div>
              </details>
              {Object.keys(prefs?.blocked ?? {}).length > 0 && <h3>Blocked</h3>}
              {Object.entries(prefs?.blocked ?? {}).map(([id, name]) => (
                <div className="line" key={id}>
                  <small>
                    {name} · <code>{safety(id)}</code>
                  </small>
                  <button onClick={() => act("block", id)}>Unblock</button>
                </div>
              ))}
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
                  : "Paste this private ticket into Receive ticket in Bloop on a computer. Never search it. For a phone, use Connect a phone instead."}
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
                    .catch((e) => report(e))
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
