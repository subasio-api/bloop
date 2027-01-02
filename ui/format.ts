// Times, names and messages as people read them.
import { size } from "./people-view";
import type { Job } from "./types";

export const ended = (j: Job) =>
  ["Complete", "Held", "Canceled", "Failed", "Declined"].includes(j.state);
export const timeLeft = (seconds: number) => {
  if (seconds < 60) return "Less than a minute left";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `About ${minutes} min left`;
  const hours = Math.floor(minutes / 60);
  if (hours >= 48) return "More than 2 days left";
  return `About ${hours} h${minutes % 60 ? ` ${minutes % 60} min` : ""} left`;
};
/** How fast something goes, from MB/s. A slow line is slow, but never "0.0". */
export const pace = (speed: number) => `${size(speed * 1e6)}/s`;
export const day = (at: number) => {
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
export const clock = (at: number) =>
  new Date(at).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
/** Say what went wrong and what to do. Messages already written for people pass through. */
export const explain = (e: unknown, op = "") => {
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
export const basename = (s: string) => s.split(/[\\/]/).pop();
