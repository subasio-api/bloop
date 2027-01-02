// Bloop Interact between the desktop window and the core.
import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { cmd } from "./api";
import { overWords } from "./call-words";
import { CallBar, CallPicture, WindowChoice, type Shown } from "./call-view";
import { Glass, OWN, type Up } from "./glass";
import type { Model } from "./model";
import { keyName } from "./sound-settings";
import { inGroup } from "./talks";
import { Controls, RoomBar, type Room, type Voice } from "./voice-room";

/** How loud a person is here, on every device of theirs. */
let turning: ReturnType<typeof setTimeout> | undefined;
export function turnTo(app: Model, devices: string[], volume: number) {
  // A slider moves often; only where it stops is kept.
  clearTimeout(turning);
  turning = setTimeout(
    () =>
      void app.act("sound", JSON.stringify({ do: "volume", devices, volume })),
    120,
  );
}
/** Everybody in a room as they are shown, this person first. */
export function voicesIn(app: Model, room: Room): Voice[] {
  const { snap } = app;
  const group = snap?.messages?.groups?.find((g) => g.key === room.group);
  const people = snap?.people?.people ?? [];
  const talk = group && inGroup(group, people, snap?.presence);
  const speaks = (device: string) => room.speaking.includes(device);
  return [
    {
      key: "",
      name: "You",
      speaks: speaks(""),
      muted: room.muted,
      deaf: room.deaf,
    },
    ...room.seats.map((s) => ({
      key: s.device,
      name: talk?.named(s.device) ?? app.deviceName(s.device),
      speaks: speaks(s.device),
      muted: s.muted,
      deaf: s.deaf,
      weak: s.weak,
      ...(s.through === null
        ? { volume: s.volume }
        : { note: "On their phone" }),
    })),
  ];
}
/** Volume belongs to the person, whichever device they come with. */
export function turnIn(app: Model, room: Room, device: string, to: number) {
  const group = app.snap?.messages?.groups?.find((g) => g.key === room.group);
  const all = group?.people.find((p) => p.devices.includes(device))?.devices;
  turnTo(app, all ?? [device], to);
}

/** The call or the room, on every place of the window and above every dialog. */
export function CallSign({ app }: { app: Model }) {
  const { snap, act, deviceName, open, openMessages } = app;
  // Nothing opens over a dialog, nor over an update that has to come first.
  const modal = !!app.modal || app.gated;
  const call = snap?.call?.now;
  const room = snap?.call?.room;
  const key = app.prefs?.sound?.key;
  const held = key ? keyName(key) : undefined;
  const sound = modal ? undefined : () => open("Sound");
  const mute = (on: boolean) => act("call-mute", on ? "on" : "off");
  const deafen = (on: boolean) => act("call-deafen", on ? "on" : "off");
  if (room) {
    const group = snap?.messages?.groups?.find((g) => g.key === room.group);
    return (
      <RoomBar
        room={room}
        name={group?.name ?? "Voice room"}
        voices={voicesIn(app, room)}
        turn={(device, to) => turnIn(app, room, device, to)}
        open={modal ? undefined : () => openMessages(room.group)}
        leave={() => act("room", JSON.stringify({ do: "leave" }))}
        show={modal ? undefined : () => open("Show a window")}
        unshare={() => act("call-unshare")}
      >
        <Controls
          muted={room.muted}
          deaf={room.deaf}
          held={held}
          mute={mute}
          deafen={deafen}
          sound={sound}
        />
      </RoomBar>
    );
  }
  if (!call) return null;
  return (
    <CallBar
      call={call}
      name={deviceName(call.peer)}
      answer={() => act("call-answer")}
      end={() => act("call-end")}
      mute={mute}
      deafen={deafen}
      held={held}
      sound={sound}
      turn={(to) => turnTo(app, [call.peer], to)}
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
  const now = where(app);
  if (!here || !now) return null;
  return (
    <WindowChoice
      windows={windows}
      name={now.room ? undefined : deviceName(now.peer)}
      again={look}
      choose={async (w) => {
        const pick = JSON.stringify({ window: w.id, private: w.private });
        if (await act("call-share", pick)) close();
      }}
    />
  );
}

/** Where windows are shown right now: in a room or in a call, never in both. */
function where(app: Model) {
  const { room, now: call } = app.snap?.call ?? {};
  if (room && !room.why)
    return {
      room: true,
      peer: room.watches ?? "",
      watches: !!room.watches,
      shares: !!room.shares,
    };
  if (!call || call.state !== "talking") return;
  const { peer, watches, shares } = call;
  return { room: false, peer, watches, shares: !!shares };
}
/** Exists only while a window is shown, there or here. */
export function CallScreen({ app }: { app: Model }) {
  const now = where(app);
  if (!now || !(now.watches || now.shares)) return null;
  // In a room it stays while one window takes the place of another.
  return <Picture key={now.room ? "" : now.peer} app={app} />;
}
function Picture({ app }: { app: Model }) {
  const { deviceName, drag, send, report, fail } = app;
  const [, redraw] = useState(0);
  const [glass, set] = useState<{ theirs: Glass; own: Glass }>();
  const pointed = useRef(0);
  const now = where(app);
  const peer = now?.peer;
  const last = useRef(peer);
  if (peer) last.current = peer;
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
        kind < OWN && last.current ? deviceName(last.current) : "This computer",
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
  if (!glass || !now) return null;
  return (
    <CallPicture
      key={String(now.watches)}
      peer={peer || undefined}
      own={!now.watches}
      name={peer ? deviceName(peer) : undefined}
      glass={now.watches ? glass.theirs : glass.own}
      over={!!peer && drag === peer}
      drag={drag}
      send={() => peer && send(peer)}
      point={(m) => {
        // As often as a screen shows it, and always where a line begins.
        const at = performance.now();
        if (!m.begins && at - pointed.current < 16) return;
        pointed.current = at;
        say({ say: "mark", ...m });
      }}
    />
  );
}
