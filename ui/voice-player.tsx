// Plays a voice note, on the desktop and on the phone. One that is still being
// spoken plays as far as it is here, and goes on as more of it arrives.
import { useEffect, useRef, useState } from "react";
import { Pause, Play } from "lucide-react";

export type Voice = {
  /** How long it is so far, in milliseconds. */
  ms: number;
  /** How many pieces are here, in order. */
  parts: number;
  /** Nothing is missing and nothing more comes. */
  whole: boolean;
};
export const length = (ms: number) => {
  const s = Math.max(0, Math.round(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
/** Only one is heard at a time. */
let silence: (() => void) | undefined;

export function VoicePlayer({
  voice,
  load,
}: {
  voice: Voice;
  /** The sound, as far as it is here. */
  load(): Promise<Blob>;
}) {
  const [playing, setPlaying] = useState(false),
    [at, setAt] = useState(0),
    [problem, setProblem] = useState("");
  const audio = useRef<HTMLAudioElement>(undefined);
  /** What was loaded last, and how many pieces it had. */
  const got = useRef<{ parts: number; blob: Blob }>(undefined);
  /** Listening, also while waiting for the next words. */
  const wanted = useRef(false);
  const now = useRef(voice);
  now.current = voice;

  const drop = () => {
    const a = audio.current;
    audio.current = undefined;
    if (!a) return;
    a.onended = a.onerror = a.ontimeupdate = null;
    a.pause();
    URL.revokeObjectURL(a.src);
  };
  const stop = () => {
    wanted.current = false;
    audio.current?.pause();
    setPlaying(false);
  };
  useEffect(
    () => () => {
      wanted.current = false;
      drop();
    },
    [],
  );
  const fetch = async () => {
    const parts = now.current.parts;
    if (got.current?.parts !== parts)
      got.current = { parts, blob: await load() };
    return got.current!;
  };
  async function play(from: number) {
    if (silence !== stop) silence?.();
    silence = stop;
    wanted.current = true;
    setPlaying(true);
    setProblem("");
    try {
      let a = audio.current;
      if (!a || got.current?.parts !== now.current.parts) {
        // Loaded already when the finger went down: iOS plays only at once.
        const { blob } =
          got.current?.parts === now.current.parts
            ? got.current
            : await fetch();
        if (!wanted.current) return;
        drop();
        a = audio.current = new Audio(URL.createObjectURL(blob));
        a.ontimeupdate = () => setAt(a!.currentTime * 1000);
        a.onended = () => {
          const heard = a!.currentTime;
          if (got.current?.parts !== now.current.parts) void play(heard);
          else if (now.current.whole) {
            wanted.current = false;
            setPlaying(false);
            drop();
            setAt(0);
          }
          // Otherwise it goes on when the next piece is here.
        };
        a.onerror = () => {
          stop();
          setProblem("This device can’t play it.");
        };
        if (from) a.currentTime = from;
      }
      await a.play();
    } catch (e) {
      if (!wanted.current) return;
      stop();
      // The browser wants another tap now that it is loaded.
      if ((e as { name?: string })?.name !== "NotAllowedError")
        setProblem("This device can’t play it.");
    }
  }
  // It ran out of words, and here are more.
  useEffect(() => {
    if (wanted.current && audio.current?.ended)
      void play(audio.current.currentTime);
  }, [voice.parts, voice.whole]);

  return (
    <div className="voice">
      <button
        type="button"
        className="icon"
        aria-label={
          playing
            ? "Pause voice note"
            : `Play voice note, ${length(voice.ms)}`
        }
        disabled={!voice.parts}
        onPointerDown={() => void fetch().catch(() => {})}
        onClick={() =>
          playing ? stop() : void play(audio.current?.currentTime ?? 0)
        }
      >
        {playing ? <Pause /> : <Play />}
      </button>
      <progress
        aria-label="Played"
        value={Math.min(at, voice.ms)}
        max={voice.ms || 1}
      />
      <code>{length(playing || at ? at : voice.ms)}</code>
      {!voice.whole && <small>Still speaking or on its way</small>}
      {problem && <small role="alert">{problem}</small>}
    </div>
  );
}
