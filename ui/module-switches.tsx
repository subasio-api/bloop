// The optional parts of Bloop, as Settings offers them. The core says which
// ones this version has whole; one that is missing here has no words either,
// so an unfinished part cannot show up by accident. Shows nothing at all when
// there is nothing to offer.
export type ModuleName = "message" | "interact" | "reach";

export const WORDS: Record<ModuleName, [title: string, detail: string]> = {
  message: [
    "Messages",
    "Write to your own devices and to trusted friends, encrypted all the way. While it is off, none of it runs.",
  ],
  interact: [
    "Calls",
    "Call your own computers and trusted friends, and show them one window at a time. The microphone is only used in a call, in a voice room and while you test it, the screen only while you show a window. While it is off, none of it runs.",
  ],
  reach: [
    "Reach",
    "Tell this computer what to do, from here, your phone or your other computer: run commands, open apps, use its windows, or ask a free AI that runs on it. Nothing is allowed until you allow it.",
  ],
};
/** Said only where it is off. */
export const OFF = " While it is off, none of it runs.";
const known = (name: string): name is ModuleName => Object.hasOwn(WORDS, name);

/** What the switch sends: the state wanted, so a repeat changes nothing. */
export const moduleChange = (name: ModuleName, on: boolean) =>
  JSON.stringify({ name, on });

export function ModuleSwitches({
  offered,
  chosen,
  set,
}: {
  /** The modules the core offers; missing means none. */
  offered: string[] | undefined;
  chosen: Partial<Record<string, boolean>> | undefined;
  set: (change: string) => unknown;
}) {
  return (offered ?? []).filter(known).map((name) => (
    <div key={name}>
      <label>
        {WORDS[name][0]}
        <input
          type="checkbox"
          checked={!!chosen?.[name]}
          onChange={(e) => set(moduleChange(name, e.target.checked))}
        />
      </label>
      <small>{WORDS[name][1]}</small>
    </div>
  ));
}
