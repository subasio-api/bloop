// Recording a voice note, as Opus, in pieces while it is being spoken. The
// browser asks for the microphone the first time, and only when somebody
// presses the button. It is let go the moment the recording ends.

/** The longest voice note. */
export const LONGEST = 2 * 60 * 1000;
/** Only what every Bloop can play: Opus in one of these. */
const TYPES = ["audio/webm;codecs=opus", "audio/ogg;codecs=opus"];

export type Recording = {
  /** Ends it. Everything recorded was given to `piece` once this resolves. */
  stop(): Promise<void>;
};
/** What somebody reads when it cannot start. They can always write instead. */
export function whyNot(e: unknown): string {
  const name = (e as { name?: string })?.name;
  if (name === "NotAllowedError" || name === "SecurityError")
    return "Bloop can’t use the microphone. Allow it in your phone’s settings, or write instead.";
  if (name === "NotFoundError")
    return "No microphone was found. You can write instead.";
  if (name === "NotSupportedError")
    return "This browser can’t record voice notes. Update it, or write instead.";
  return "The microphone didn’t start. Try again, or write instead.";
}
export async function record(on: {
  piece(bytes: Uint8Array, ms: number): Promise<void>;
  /** It ended by itself: too long, or the phone took the microphone back. */
  ended(): void;
}): Promise<Recording> {
  const type =
    typeof MediaRecorder === "function" && navigator.mediaDevices
      ? TYPES.find((t) => MediaRecorder.isTypeSupported(t))
      : undefined;
  if (!type) throw new DOMException("No Opus here", "NotSupportedError");
  const mic = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
  });
  const release = () => mic.getTracks().forEach((t) => t.stop());
  try {
    const r = new MediaRecorder(mic, {
      mimeType: type,
      audioBitsPerSecond: 24_000,
    });
    const from = performance.now();
    let all: Promise<unknown> = Promise.resolve();
    r.ondataavailable = ({ data }) => {
      const ms = Math.min(Math.round(performance.now() - from), LONGEST);
      if (data.size)
        all = all.then(async () =>
          on.piece(new Uint8Array(await data.arrayBuffer()), ms),
        );
      // What cannot be kept is not recorded further. `stop` says so.
      all.catch(end);
    };
    let stopping = false;
    const stopped = new Promise<void>((ok) => {
      r.onstop = () => {
        clearTimeout(limit);
        document.removeEventListener("visibilitychange", away);
        release();
        ok();
        if (!stopping) on.ended();
      };
    });
    const end = () => r.state !== "inactive" && r.stop();
    const away = () => void (document.hidden && end());
    const limit = setTimeout(end, LONGEST);
    r.onerror = end;
    // A phone pauses a page that is not on screen, and the sound with it.
    document.addEventListener("visibilitychange", away);
    mic.getAudioTracks()[0]?.addEventListener("ended", end);
    r.start(1000);
    return {
      stop: async () => {
        stopping = true;
        end();
        await stopped;
        await all;
      },
    };
  } catch (e) {
    release();
    throw e;
  }
}
