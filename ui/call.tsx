// Bloop Interact between the desktop window and the core.
import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { cmd } from "./api";
import { overWords } from "./call-words";
import { CallBar, CallPicture, WindowChoice, type Shown } from "./call-view";
import { Glass, OWN, type Up } from "./glass";
import type { Model } from "./model";

/** The call, on the main window and above every dialog. */
export function CallSign({ app }: { app: Model }) {
  const { snap, act, modal, deviceName, open } = app;
  const call = snap?.call?.now;
  if (!call) return null;
  return (
    <CallBar
      call={call}
      name={deviceName(call.peer)}
      answer={() => act("call-answer")}
      end={() => act("call-end")}
      mute={(on) => act("call-mute", on ? "on" : "off")}
      show={modal ? undefined : () => open("Show a window")}
      unshare={() => act("call-unshare")}
    />
  );
}

export function WindowDialog({ app }: { app: Model }) {
  const { modal, snap, act, close, report, deviceName } = app;
  const [windows, set] = useState<Shown[]>();
  const here = modal === "Show a window";
  const look = () => {
    set(undefined);
    cmd<Shown[]>("call-windows")
      .then(set)
      .catch((e) => {
        set([]);
        report(e);
      });
  };
  useEffect(() => {
    if (here) look();
  }, [here]);
  const call = snap?.call?.now;
  if (!here || !call) return null;
  return (
    <WindowChoice
      windows={windows}
      name={deviceName(call.peer)}
      again={look}
      choose={async (w) => {
        const pick = JSON.stringify({ window: w.id, private: w.private });
        if (await act("call-share", pick)) close();
      }}
    />
  );
}

/** Exists only while a window is shown, there or here. */
export function CallScreen({ app }: { app: Model }) {
  const call = app.snap?.call?.now;
  if (!call || call.state !== "talking" || !(call.watches || call.shares))
    return null;
  return <Picture key={call.peer} app={app} />;
}
function Picture({ app }: { app: Model }) {
  const { snap, deviceName, drag, send, report, fail } = app;
  const [, redraw] = useState(0);
  const [glass, set] = useState<{ theirs: Glass; own: Glass }>();
  const pointed = useRef(0);
  const peer = snap?.call?.now?.peer;
  const say = (up: Up) =>
    void cmd("call-point", JSON.stringify(up)).catch(() => {});
  useEffect(() => {
    const changed = () => redraw((n) => n + 1);
    const both = {
      theirs: new Glass(say, changed),
      // The picture of this computer comes from here, so nothing is lost.
      own: new Glass(() => {}, changed),
    };
    const to = new Channel<ArrayBuffer>();
    to.onmessage = (m) => {
      const [kind, rest] = [new Uint8Array(m)[0], new Uint8Array(m, 1)];
      if (kind < OWN) both.theirs.take(kind, rest);
      else both.own.take(kind - OWN, rest);
      // It ended by itself, and the picture is about to go away.
      const { over } = kind < OWN ? both.theirs : both.own;
      const why = overWords(
        over ?? "over",
        kind < OWN && peer ? deviceName(peer) : "This computer",
      );
      // Of a lost connection the call tells.
      if (why && over !== "lost") fail(why);
    };
    invoke("look", { to }).catch(report);
    set(both);
    return () => {
      to.onmessage = () => {};
      void cmd("call-blind").catch(() => {});
      both.theirs.close();
      both.own.close();
    };
  }, []);
  const call = snap?.call?.now;
  if (!glass || !call) return null;
  return (
    <CallPicture
      key={String(call.watches)}
      call={call}
      name={deviceName(call.peer)}
      glass={call.watches ? glass.theirs : glass.own}
      over={drag === call.peer}
      drag={drag}
      send={() => send(call.peer)}
      point={(m) => {
        // As often as a screen shows it, and always where a line begins.
        const now = performance.now();
        if (!m.begins && now - pointed.current < 16) return;
        pointed.current = now;
        say({ say: "mark", ...m });
      }}
    />
  );
}
