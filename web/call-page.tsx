// The page of a call. Nothing of it
// exists while calls are off, and the microphone is asked for by a call
// alone.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { FileUp, Hand, Mic, MicOff, Pencil, PhoneOff } from "lucide-react";
import { Avatar } from "../ui/chat-lines";
import { overWords, whyEnded } from "../ui/call-words";
import { GlassView } from "../ui/glass-view";
import { useAwake } from "./awake";
import type { Bloop, Device } from "./bloop";
import { PhoneCall } from "./call";

export function CallPage({
  bloop,
  device,
  back,
  send,
  above,
  room,
}: {
  bloop: Bloop;
  device: Device;
  back(): void;
  send(files: File[]): void;
  /** What waits for an answer meanwhile. */
  above?: ReactNode;
  /** The voice room to go into through that computer, and who is who there. */
  room?: { group: string; name: string; named(device: string): string };
}) {
  const [, redraw] = useState(0);
  const [call, setCall] = useState<PhoneCall>();
  const [draws, draw] = useState(false);
  const [sent, setSent] = useState("");
  const [ended, setEnded] = useState("");
  const pointed = useRef(0);
  const picker = useRef<HTMLInputElement>(null);
  const { name } = device;
  function begin() {
    setSent("");
    const now = PhoneCall.start(
      bloop.caller(),
      device.route,
      bloop.wire(device.id),
      () => redraw((n) => n + 1),
      (why) => setEnded(overWords(why, name)),
      room?.group,
    );
    setCall(now);
    bloop.calling = now;
    return now;
  }
  useAwake(!!call && call.state !== "ended");
  useEffect(() => {
    const first = begin();
    return () => {
      (bloop.calling ?? first).end();
      bloop.calling = undefined;
    };
  }, [device.id]);
  if (!call) return null;
  const { state, glass } = call;
  const over = state === "ended";
  const words = over
    ? whyEnded(call.why ?? "over", name)
    : state === "talking"
      ? room
        ? `In the voice room, through ${name}`
        : `Talking with ${name}`
      : state === "ringing"
        ? `Ringing at ${name}…`
        : room
          ? "Going in…"
          : `Calling ${name}…`;
  return (
    <main className="calling">
      <h1 className="clip">{room?.name ?? name}</h1>
      <p role={over ? "alert" : "status"}>{words}</p>
      {state === "talking" && call.theyMuted && <small>They are muted</small>}
      {room && state === "talking" && (
        <ul className="inside" aria-label="In the room">
          {[...new Set(["", device.id, ...call.others].map(room.named))].map(
            (who) => (
              <li key={who}>
                <Avatar name={who} />
                <small className="clip">{who}</small>
              </li>
            ),
          )}
        </ul>
      )}
      {above}
      {glass && (
        <section aria-label="Their window">
          <GlassView
            glass={glass}
            name={name}
            voice
            draws={draws}
            point={(m) => {
              const now = performance.now();
              if (!m.begins && now - pointed.current < 16) return;
              pointed.current = now;
              call.window({ say: "mark", ...m });
            }}
          />
          <div className="line">
            <small className="grow">
              {draws ? "Draw on it. It fades." : "Touch to point at something."}
            </small>
            <button aria-pressed={draws} onClick={() => draw(!draws)}>
              {draws ? <Hand /> : <Pencil />} {draws ? "Point" : "Draw"}
            </button>
          </div>
        </section>
      )}
      {!glass && ended && !over && <small role="status">{ended}</small>}
      {sent && <small role="status">{sent}</small>}
      <input
        ref={picker}
        type="file"
        multiple
        hidden
        aria-label={`Files for ${name}`}
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          e.target.value = "";
          if (!files.length) return;
          send(files);
          setSent(
            `Sending ${files.length === 1 ? files[0].name : `${files.length} files`} to ${name}.`,
          );
        }}
      />
      {over ? (
        <div className="pair">
          <button onClick={back}>Back</button>
          <button className="primary" onClick={begin}>
            {room ? "Go in again" : "Call again"}
          </button>
        </div>
      ) : (
        <>
          <div className="pair">
            <button
              aria-pressed={call.muted}
              onClick={() => call.mute(!call.muted)}
            >
              {call.muted ? <MicOff /> : <Mic />}
              {call.muted ? "Unmute" : "Mute"}
            </button>
            {!room && (
              <button onClick={() => picker.current!.click()}>
                <FileUp /> Send files
              </button>
            )}
          </div>
          <button
            className="danger big"
            onClick={() => {
              call.end();
              back();
            }}
          >
            <PhoneOff />{" "}
            {state !== "talking" ? "Cancel" : room ? "Leave" : "Hang up"}
          </button>
        </>
      )}
    </main>
  );
}
