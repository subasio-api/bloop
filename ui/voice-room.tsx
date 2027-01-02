// Talking, wherever one is in the window: the bar that stays while a call or a
// room lasts, who is in it, and the voice room of a group. No Tauri in it.
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  AppWindow,
  AudioLines,
  Headphones,
  HeadphoneOff,
  Mic,
  MicOff,
  PhoneOff,
  Settings2,
  Volume2,
  VolumeX,
} from "lucide-react";
import { whyEnded, type CallEnd, type Mode } from "./call-words";
import { Avatar } from "./chat-lines";
import { list } from "./talks";
import "./voice.css";

export type Seat = {
  device: string;
  /** The computer a phone talks through. */
  through: string | null;
  muted: boolean;
  deaf: boolean;
  weak: boolean;
  volume: number;
};
export type Room = {
  group: string;
  open: boolean;
  why: CallEnd | null;
  muted: boolean;
  deaf: boolean;
  mic: boolean;
  /** Who speaks right now. This computer is the empty one. */
  speaking: string[];
  seats: Seat[];
  /** The program whose window they see. */
  shares?: string | null;
  picture?: Mode;
  /** The device that shows a window here. */
  watches?: string | null;
};
/** Somebody in a call or a room, as they are shown. */
export type Voice = {
  key: string;
  name: string;
  speaks: boolean;
  muted?: boolean;
  deaf?: boolean;
  weak?: boolean;
  /** Said below the name. */
  note?: string;
  /** How loud they are here. Missing where that can’t be changed. */
  volume?: number;
};

const percent = (v: number) => `${Math.round(v * 100)} %`;

/** One of them. A click opens how loud they are. */
export function Face({
  voice,
  small,
  turn,
}: {
  voice: Voice;
  small?: boolean;
  turn?: (volume: number) => unknown;
}) {
  const { name, speaks, muted, deaf, weak, note, volume } = voice;
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(volume ?? 1);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => setAt(volume ?? 1), [volume]);
  useEffect(() => {
    if (!open) return;
    const away = (e: Event) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [open]);
  const silent = volume === 0;
  const says = [
    speaks ? "speaking" : "",
    deaf ? "hears nobody" : muted ? "muted" : "",
    silent ? "turned off for you" : "",
    weak ? "weak connection" : "",
  ].filter(Boolean);
  const face = (
    <>
      <span className={speaks && !silent ? "ring speaks" : "ring"}>
        <Avatar name={name} />
        {(deaf || muted || silent) && (
          <span className="mark">
            {silent ? <VolumeX /> : deaf ? <HeadphoneOff /> : <MicOff />}
          </span>
        )}
      </span>
      {!small && (
        <span className="grow">
          <strong className="clip">{name}</strong>
          {(weak || note) && (
            <small className="clip">{weak ? "Weak connection" : note}</small>
          )}
        </span>
      )}
    </>
  );
  const label = [name, ...says].join(", ");
  if (volume === undefined || !turn)
    return (
      <div className="face" role="group" aria-label={label} title={name}>
        {face}
      </div>
    );
  return (
    <div
      className="face"
      ref={box}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        e.stopPropagation();
        e.preventDefault();
        setOpen(false);
        box.current?.querySelector("button")?.focus();
      }}
    >
      <button
        className="plain"
        aria-expanded={open}
        aria-label={`${label}. Volume`}
        title={name}
        onClick={() => setOpen(!open)}
      >
        {face}
      </button>
      {open && (
        <div className="loudness" role="group" aria-label={`Volume of ${name}`}>
          <strong className="clip">{name}</strong>
          <label>
            <Volume2 aria-hidden="true" />
            <input
              type="range"
              aria-label={`Volume of ${name}`}
              aria-valuetext={percent(at)}
              min={0}
              max={2}
              step={0.05}
              value={at}
              autoFocus
              onChange={(e) => {
                const to = Number(e.target.value);
                setAt(to);
                turn(to);
              }}
            />
            <span>{percent(at)}</span>
          </label>
          <small>Only for you. They don’t see it.</small>
          {at !== 1 && (
            <button
              onClick={() => {
                setAt(1);
                turn(1);
              }}
            >
              As they are
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** Mute, hear nobody, and how one talks. The same in a call and in a room. */
export function Controls({
  muted,
  deaf,
  held,
  mute,
  deafen,
  sound,
}: {
  muted: boolean;
  deaf: boolean;
  /** The key that is held to talk, if there is one. */
  held?: string;
  mute: (on: boolean) => unknown;
  deafen: (on: boolean) => unknown;
  sound?: () => unknown;
}) {
  const silent = muted || deaf;
  return (
    <>
      <button
        aria-pressed={silent}
        title={held ? `Hold ${held} to talk` : undefined}
        // Whoever hears nobody wants to hear them again before they talk.
        onClick={() => mute(!silent)}
      >
        {silent ? <MicOff /> : <Mic />}
        {silent ? "Unmute" : "Mute"}
      </button>
      <button
        className="icon"
        aria-pressed={deaf}
        title={deaf ? "Hear them again" : "Hear nobody for now"}
        aria-label={deaf ? "Hear them again" : "Hear nobody for now"}
        onClick={() => deafen(!deaf)}
      >
        {deaf ? <HeadphoneOff /> : <Headphones />}
      </button>
      {sound && (
        <button
          className="icon"
          title="Sound settings"
          aria-label="Sound settings"
          onClick={sound}
        >
          <Settings2 />
        </button>
      )}
    </>
  );
}

/** The bar of a room. It stays while one writes or sends files elsewhere. */
export function RoomBar({
  room,
  name,
  voices,
  turn,
  open,
  leave,
  show,
  unshare,
  children,
}: {
  room: Room;
  /** The name of the group. */
  name: string;
  voices: Voice[];
  turn: (device: string, volume: number) => unknown;
  /** Shows the group. */
  open?: () => unknown;
  /** Goes out, or puts away why it ended. */
  leave: () => unknown;
  /** Missing where the list of windows is already open. */
  show?: () => unknown;
  unshare: () => unknown;
  children?: ReactNode;
}) {
  const over = !!room.why;
  const others = voices.length - 1;
  const more = over
    ? ""
    : !room.open
      ? "Opening the microphone…"
      : !room.mic
        ? "No microphone here. They can’t hear you, but you hear them"
        : room.deaf
          ? "You hear nobody, and they don’t hear you"
          : !others
            ? "Nobody else is here yet. They see that you are"
            : room.muted
              ? "You are muted"
              : "";
  return (
    <aside role="status" className="call" aria-label="Voice room">
      <div className="where">
        {over ? (
          <strong>{whyEnded(room.why!, name, "computer")}</strong>
        ) : open ? (
          <button className="plain" onClick={open}>
            <AudioLines />
            <span className="clip">{name}</span>
          </button>
        ) : (
          <strong className="clip">{name}</strong>
        )}
        {more && <small>{more}</small>}
        {!over && room.shares && (
          <small>Everybody here sees your {room.shares} window</small>
        )}
      </div>
      {!over && (
        <div className="faces" role="group" aria-label="In the room">
          {voices.map((v) => (
            <Face
              key={v.key}
              small
              voice={v}
              turn={(volume) => turn(v.key, volume)}
            />
          ))}
        </div>
      )}
      <span className="actions">
        {!over && children}
        {!over && room.shares ? (
          <button onClick={unshare}>
            <AppWindow /> Stop showing
          </button>
        ) : (
          !over &&
          room.open &&
          show && (
            <button onClick={show}>
              <AppWindow /> Show a window
            </button>
          )
        )}
        {over ? (
          <button onClick={leave}>Dismiss</button>
        ) : (
          <button className="danger" onClick={leave}>
            <PhoneOff /> Leave
          </button>
        )}
      </span>
    </aside>
  );
}

/** The voice room at the top of a group’s conversation. */
export function RoomRow({
  room,
  voices,
  inside,
  busy,
  join,
  turn,
}: {
  /** While this person is in it. */
  room?: Room;
  voices: Voice[];
  /** The names of those who are in it, while this person is not. */
  inside: string[];
  /** In a call, which has to end first. */
  busy: boolean;
  join: () => unknown;
  turn: (device: string, volume: number) => unknown;
}) {
  if (room)
    return (
      <section className="stage" aria-label="Voice room">
        {voices.map((v) => (
          <Face key={v.key} voice={v} turn={(volume) => turn(v.key, volume)} />
        ))}
      </section>
    );
  return (
    <section className="stage" aria-label="Voice room">
      <span className={inside.length ? "ring some" : "ring"}>
        <AudioLines />
      </span>
      <div className="grow">
        <strong>Voice room</strong>
        <small className="clip">
          {inside.length
            ? `${list(inside)} ${inside.length > 1 ? "are" : "is"} talking`
            : "Nobody is in it. Others see when you are"}
        </small>
      </div>
      <button
        className={inside.length ? "primary" : ""}
        disabled={busy}
        title={busy ? "End your call first" : undefined}
        onClick={join}
      >
        Join
      </button>
    </section>
  );
}
