// What is said about a call and about a window that is shown, the same on a
// computer and a phone. One plain sentence, and what to do.
export type CallEnd =
  | "over"
  | "declined"
  | "no-answer"
  | "busy"
  | "not-allowed"
  | "off"
  | "away"
  | "lost"
  | "no-channel"
  | "no-sound"
  | "moved"
  | "outside"
  | "no-microphone";

export function whyEnded(
  why: CallEnd,
  name: string,
  here: "phone" | "computer" = "phone",
): string {
  switch (why) {
    case "over":
      return "The call ended.";
    case "declined":
      return `${name} can’t talk right now. Try again later.`;
    case "no-answer":
      return `Nobody answered at ${name}. Try again later.`;
    case "busy":
      return `${name} is in another call. Try again later.`;
    case "not-allowed":
      return `${name} doesn’t take calls from this ${here}. Allow them there first.`;
    case "off":
      return `Calls are off on ${name}. Turn them on there first.`;
    case "away":
      return `${name} can’t be reached. Check that Bloop is open there.`;
    case "lost":
      return "The connection was lost. Call again.";
    case "no-channel":
      return `There is no direct connection to ${name}. Use the same Wi-Fi and try again.`;
    case "no-sound":
      return "Bloop can’t use the speakers. Check the sound settings, then call again.";
    case "outside":
      return `Nobody is in the voice room at ${name} right now. Go in on a computer first.`;
    case "moved":
      return "You went on at another device of yours.";
    case "no-microphone":
      return "Bloop can’t use the microphone. Allow it in your phone’s settings.";
  }
}

export type Mode = "moving" | "still" | "voice-only";
/** While the line is weak the voice comes first. Empty when all is well. */
export const weakWords = (mode: Mode, voice: boolean) =>
  mode === "moving"
    ? ""
    : mode === "still"
      ? "The connection is weak. The picture follows once nothing moves."
      : voice
        ? "The connection is weak. The picture is paused so that you can keep talking."
        : "The connection is weak. The picture is paused until it is better.";
/** Why a touch did nothing. Empty when it did. */
export function heldWords(why: string, name: string): string {
  switch (why) {
    case "":
      return "";
    case "person":
      return `Someone is using ${name}. Wait a moment, then try again.`;
    case "behind":
      return "The window was behind others. Try again now.";
    case "hands-not-allowed":
      return `${name} doesn’t let Bloop use its mouse and keyboard. Allow Bloop there, in its settings under Accessibility.`;
    case "private":
      return "Something private is open there. Try again once it is closed.";
    case "gone":
      return "That window was closed. Choose another one.";
    default:
      return "That didn’t work. Try again.";
  }
}
/** Why the picture ended. Empty when somebody here or there just ended it. */
export function overWords(why: string, name: string): string {
  switch (why) {
    case "over":
      return "";
    case "gone":
      return "That window was closed. Choose another one.";
    case "private":
      return "That window is private. Choose another one.";
    case "screen-not-allowed":
      return `${name} doesn’t let Bloop see its windows. Allow Bloop there, in its settings under Screen Recording.`;
    case "no-screen":
      return `${name} can’t show windows. Update Bloop there.`;
    case "busy":
      return "Another device is looking at a window there. End that first.";
    case "expired":
      return `The time is over. Allow it again on ${name}.`;
    case "killed":
    case "revoked":
    case "no-lease":
    case "not-yours":
      return `${name} took this back. Allow it again there.`;
    case "lost":
    case "away":
      return "The connection was lost. Try again.";
    default:
      return "That window can’t be shown. Choose another one.";
  }
}
