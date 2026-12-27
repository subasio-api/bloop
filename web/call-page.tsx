// Bloop Interact on the phone: its switch, and the page of a call. Nothing of it
// exists while the switch is off, and the microphone is asked for by a call
// alone.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { FileUp, Hand, Mic, MicOff, Pencil, PhoneOff } from "lucide-react";
import { overWords, whyEnded } from "../ui/call-words";
import { GlassView } from "../ui/glass-view";
import type { Bloop, Device } from "./bloop";
import { PhoneCall } from "./call";

export function CallPage({
  bloop,
  device,
  back,
  send,
  above,
}: {
  bloop: Bloop;
  device: Device;
  back(): void;
  send(files: File[]): void;
  /** What waits for an answer meanwhile. */
  above?: ReactNode;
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
    );
    setCall(now);
    bloop.calling = now;
    return now;
  }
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
      ? `Talking with ${name}`
      : state === "ringing"
        ? `Ringing at ${name}…`
        : `Calling ${name}…`;
  return (
    <main className="calling">
      <h1 className="clip">{name}</h1>
      <p role={over ? "alert" : "status"}>{words}</p>
      {state === "talking" && call.theyMuted && <small>They are muted</small>}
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
            Call again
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
            <button onClick={() => picker.current!.click()}>
              <FileUp /> Send files
            </button>
          </div>
          <button
            className="danger big"
            onClick={() => {
              call.end();
              back();
            }}
          >
            <PhoneOff /> {state === "talking" ? "Hang up" : "Cancel"}
          </button>
        </>
      )}
    </main>
  );
}

export function InteractSettings({ bloop }: { bloop: Bloop }) {
  const [problem, setProblem] = useState("");
  return (
    <details className="settings">
      <summary>Bloop Interact{bloop.interact ? " · On" : ""}</summary>
      <div className="panel">
        <label className="switch">
          <span className="grow">Bloop Interact</span>
          <input
            type="checkbox"
            role="switch"
            checked={bloop.interact}
            onChange={(e) =>
              setProblem(
                bloop.setInteract(e.target.checked)
                  ? ""
                  : "This browser won’t remember that, so nothing changed.",
              )
            }
          />
        </label>
        <small>
          Call your computers and see a window they show you. It has to be
          turned on there too. The microphone is only used during a call.
        </small>
        {problem && (
          <small className="bad" role="alert">
            {problem}
          </small>
        )}
      </div>
    </details>
  );
}
