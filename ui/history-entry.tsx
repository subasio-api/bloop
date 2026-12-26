// Pieces of one history entry: who it was with (Person → Device), how it
// travelled, and its file list with a reveal link per file. Plain functions of
// their props, like history-thread.tsx, so tests mount them without Tauri.
import type { Act } from "./request-cards";
import type { Person } from "./people-view";

export type ListedJob = {
  at: number;
  sending: boolean;
  count: number;
  state: string;
  /** What a send picked, as paths on this computer. */
  sources?: string[];
  /** Where a receive saved each file, as paths on this computer. */
  received?: string[];
};

/** "Alex · MacBook" when the device belongs to a person with another name,
 *  otherwise just the device. `device` is the name already shown for it. */
export function who(
  peer: string,
  device: string,
  people: Person[] | undefined,
): string {
  if (!peer) return device;
  const person = people?.find((p) => p.devices.some((d) => d.key === peer));
  const name = person?.name.trim() ?? "";
  if (!name || name.toLowerCase() === device.trim().toLowerCase()) return device;
  return `${name} · ${device}`;
}

/** How the transfer travelled, as the core named it, or "" when unknown.
 *  Older entries said "Direct" for every direct path; they are shown as is. */
export function routeText(route: string | undefined): string {
  const r = route?.trim() ?? "";
  return ROUTES.includes(r) ? r : "";
}
/** "Personal relay" is the owner's own fast relay; "Encrypted relay" a shared
 *  public one, the slow last fallback. */
const ROUTES = ["LAN", "Direct", "Personal relay", "Encrypted relay"];

const base = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() || path;

/** The paths an entry lists, in the order the core reports them. */
export function listed(j: ListedJob): string[] {
  if (j.state === "Note") return [];
  return (j.sending ? j.sources : j.received) ?? [];
}

/** The expandable file list. Each Show asks the core to reveal the file at
 *  that position of this entry; the page never hands it a path. */
export function FileList({ job: j, act }: { job: ListedJob; act: Act }) {
  const paths = listed(j);
  // A single received file already has Show in folder on the entry.
  if (!paths.length || (!j.sending && paths.length < 2)) return null;
  const summary = j.sending
    ? paths.length === 1
      ? "1 item sent"
      : `${paths.length} items sent`
    : paths.length < j.count
      ? `${paths.length} of ${j.count} files listed`
      : `${paths.length} files saved`;
  return (
    <details className="notes files">
      <summary>{summary}</summary>
      <ul aria-label="Files">
        {paths.map((path, i) => (
          <li key={`${i}-${path}`}>
            <small className="clip" title={path}>
              {base(path)}
            </small>
            <button
              type="button"
              className="plain"
              aria-label={`Show ${base(path)} in folder`}
              onClick={() => act("reveal-file", JSON.stringify({ at: j.at, i }))}
            >
              Show
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}
