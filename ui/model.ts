// The window's shared state and what can be done with it. Each part of the
// window takes from here what it shows.
import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { safety } from "./people-view";
import { who } from "./history-entry";
import { routeLabel } from "./route";
import { blocksWorkspace, type UpdateOp } from "./update-gate";
import { cmd } from "./api";
import { ended, explain } from "./format";
import { applySnapshot } from "./live";
import { useBloopEvents } from "./events";
import type { Calls } from "./call-view";
import type { Op } from "./ops";
import type { Place } from "./sections";
import type { QR, Snapshot } from "./types";

// The last choice, so the first frame already has the right colors.
const systemLight = matchMedia("(prefers-color-scheme: light)");

export type Model = ReturnType<typeof useBloop>;

export function useBloop() {
  const shown = useRef<Snapshot | undefined>(undefined);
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
    [copiedText, setCopiedText] = useState("");
  /** Which part of the window is shown. */
  const [place, go] = useState<Place>("send");
  const [message, setMessage] = useState("");
  const latestMessage = useRef(message);
  latestMessage.current = message;
  const [sizes, setSizes] = useState<Record<string, number | null>>({});
  shown.current = snap;
  /** An update has to come first. */
  const blocked = useRef(false);
  useEffect(() => {
    if (!files.length) return;
    // An answer about an earlier selection must not replace a later one.
    let current = true;
    cmd<[string, number | null][]>("measure", "", files)
      .then((all) => current && setSizes(Object.fromEntries(all)))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [files]);
  const [systemIsLight, setSystemIsLight] = useState(systemLight.matches);
  useEffect(() => {
    const follow = () => setSystemIsLight(systemLight.matches);
    systemLight.addEventListener("change", follow);
    return () => systemLight.removeEventListener("change", follow);
  }, []);
  const latest = useRef(files);
  latest.current = files;
  const add = (paths: string[]) => {
    // What was picked, dropped or pasted shows where it is sent from.
    if (paths.length) go("send");
    stage((prev) => Array.from(new Set([...prev, ...paths])));
  };
  const native = isTauri();
  const report = (e: unknown, op = "") => fail(explain(e, op));
  async function refresh() {
    const s = await cmd<Snapshot>("snapshot");
    set((now) => applySnapshot(now, s));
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
  async function act(op: Op, value = "") {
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
  /** The person whose messages are open. */
  const [talk, setTalk] = useState("");
  /** Takes files dropped on the window while messages are open. */
  const attach = useRef<((paths: string[]) => void) | undefined>(undefined);
  /** The transfers that the open conversation shows by itself. */
  const [askedHere, setAskedHere] = useState("");
  /** A message in that conversation to show, until it is shown. */
  const [sought, seek] = useState<number>();
  function openMessages(person: string, message?: number) {
    setTalk(person);
    seek(message);
    go("message");
    open("");
  }
  // From anywhere, unless something else waits for an answer.
  useEffect(() => {
    const jump = (e: KeyboardEvent) => {
      if (
        !(e.metaKey || e.ctrlKey) ||
        e.altKey ||
        e.shiftKey ||
        e.key.toLowerCase() !== "k" ||
        !shown.current
      )
        return;
      // A terminal of Reach has its own use for these keys.
      if ((e.target as Element | null)?.closest?.(".xterm")) return;
      e.preventDefault();
      open((now) =>
        now === "Jump to" ? "" : now || blocked.current ? now : "Jump to",
      );
    };
    window.addEventListener("keydown", jump);
    return () => window.removeEventListener("keydown", jump);
  }, []);
  useBloopEvents({
    native,
    shown,
    set,
    refresh,
    report,
    fail,
    add: (paths) => (attach.current ?? add)(paths),
    over,
    send,
  });
  // Only while messages are on is anything heard, or asked, about them.
  const messaging = !!snap?.messages;
  useEffect(() => {
    if (!native || !messaging) return;
    const heard = listen("messages", () => {
      if (!document.hidden) void refresh().catch(() => {});
    });
    // A window that cannot listen still has the poll.
    heard.catch(() => {});
    return () => void heard.then((stop) => stop()).catch(() => {});
  }, [native, messaging]);
  /** The device whose Reach is open. */
  const [reachFor, setReachFor] = useState("");
  function openReach(id: string) {
    setReachFor(id);
    open("Reach");
  }
  // As with messages: while Reach is off nothing is heard of it.
  const reaching = !!snap?.reach;
  useEffect(() => {
    if (!reaching && modal === "Reach") open("");
    if (!native || !reaching) return;
    const heard = listen("reach", () => {
      if (!document.hidden) void refresh().catch(() => {});
    });
    heard.catch(() => {});
    return () => void heard.then((stop) => stop()).catch(() => {});
  }, [native, reaching]);
  // And with calls.
  const calling = !!snap?.call;
  const calls = snap?.call;
  const talkingNow =
    calls?.now?.state === "talking" || (!!calls?.room?.open && !calls.room.why);
  useEffect(() => {
    if (!talkingNow && modal === "Show a window") open("");
  }, [talkingNow, modal]);
  useEffect(() => {
    if (!native || !calling) return;
    let before = "";
    const heard = listen<Calls | null>("call", ({ payload }) => {
      if (document.hidden) return;
      if (payload) set((now) => now && { ...now, call: payload });
      // Who speaks changes all the time, and nothing else has to be asked.
      const { now, room } = payload ?? {};
      const still = JSON.stringify([
        now && { ...now, speaking: 0 },
        room && { ...room, speaking: 0 },
        payload?.rooms,
      ]);
      if (payload && still === before) return;
      before = still;
      void refresh().catch(() => {});
    });
    heard.catch(() => {});
    return () => void heard.then((stop) => stop()).catch(() => {});
  }, [native, calling]);
  const [release, announce] = useState("");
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
      return (
        "Reachable" + (status.route ? " · " + routeLabel(status.route) : "")
      );
    // A phone sleeps when Bloop is not on its screen, so that is the rule.
    if (status?.state === "Unreachable")
      return phoneIds.has(id)
        ? "Asleep. Open Bloop on it to receive"
        : "Not reachable · Can queue";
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
  const personDevice = (id: string) =>
    who(id, deviceName(id), snap?.people?.people);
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
      ["Transferring", "Paused", "Reconnecting", "Holding"].includes(j.state),
    ).length;
  blocked.current = gated;
  // A dialog sits above everything, so none stays open over the update.
  useEffect(() => {
    if (gated) open("");
  }, [gated]);
  return {
    place,
    go,
    snap,
    files,
    stage,
    error,
    fail,
    busy,
    drag,
    modal,
    open,
    qr,
    code,
    ticket,
    edit,
    copied,
    copy,
    textDraft,
    setTextDraft,
    copiedText,
    setCopiedText,
    message,
    setMessage,
    sizes,
    light,
    theme,
    native,
    report,
    refresh,
    act,
    updating,
    updateAct,
    pick,
    send,
    phoneInterfaces,
    phoneInterface,
    setPhoneInterface,
    openPhone,
    phoneApp,
    openConnectPhone,
    phone,
    stageText,
    close,
    release,
    announce,
    deviceKey,
    setDeviceKey,
    deviceReview,
    setDeviceReview,
    pairCode,
    setPairCode,
    joining,
    pairWith,
    finishPairing,
    copyingCode,
    copyDeviceCode,
    reviewDevice,
    saveReviewedDevice,
    refreshNetwork,
    prefs,
    nearby,
    nearbyIds,
    peers,
    pinned,
    phoneIds,
    orderedPeers,
    jobs,
    moving,
    history,
    presenceLabel,
    deviceName,
    personDevice,
    last,
    retryable,
    receive,
    update,
    gated,
    running,
    talk,
    openMessages,
    askedHere,
    setAskedHere,
    sought,
    seek,
    reachFor,
    openReach,
    attach,
  };
}
