// "Send again" for a history entry: the same files to the same computer, or
// to another saved computer picked here. A plain function of its props, so a
// test can mount it with no Tauri. The window runs the command; the core
// checks which files are still on disk and names any that are gone.

export type AgainJob = {
  at: number;
  peer: string;
  sending: boolean;
  sources?: string[];
};

/** Only an entry that sent files from this computer can send them again. */
export const canSendAgain = (j: AgainJob) =>
  j.sending && (j.sources?.length ?? 0) > 0 && !!j.peer;

/** The command value: the entry's time, and the chosen computer if any. */
export const againValue = (at: number, to = "") =>
  to ? JSON.stringify({ at, to }) : JSON.stringify({ at });

/** The calm notice after a send again that had to leave files behind. Empty
 *  when nothing was missing. Names every file, in the order the core gave. */
export const missingNotice = (missing?: string[]) =>
  missing?.length ? `Sent without ${missing.join(", ")}: moved or deleted.` : "";

export function SendAgain({
  job: j,
  devices,
  busy,
  send,
}: {
  job: AgainJob;
  /** Saved computers: id and the name shown. */
  devices: { id: string; name: string }[];
  /** A send again from this entry is under way. */
  busy: boolean;
  /** Runs the send; `to` is empty for the computer it first went to. */
  send: (value: string) => void;
}) {
  if (!canSendAgain(j)) return null;
  // The original computer is the plain button, so it is not offered twice.
  const others = devices.filter((d) => d.id !== j.peer);
  return (
    <>
      <button disabled={busy} onClick={() => send(againValue(j.at))}>
        Send again
      </button>
      {others.length > 0 && (
        <select
          aria-label="Send again to"
          value=""
          disabled={busy}
          onChange={(e) => {
            const to = e.currentTarget.value;
            if (to) send(againValue(j.at, to));
          }}
        >
          <option value="">Send again to…</option>
          {others.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      )}
    </>
  );
}
