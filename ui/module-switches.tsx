// The optional parts of Bloop, as Settings offers them. The core says which
// ones this version has whole; one that is missing here has no words either,
// so an unfinished part cannot show up by accident. Shows nothing at all when
// there is nothing to offer.
export type ModuleName = "message" | "interact" | "reach";

const WORDS: Record<ModuleName, [title: string, detail: string]> = {
  message: [
    "Bloop Message",
    "Write to trusted friends, encrypted all the way to their devices. While it is off, none of it runs.",
  ],
  interact: [
    "Bloop Interact",
    "Call trusted people and show them one window at a time. The microphone and the screen are only used during a call. While it is off, none of it runs.",
  ],
  reach: [
    "Bloop Reach",
    "Check on this computer from your own phone, use its windows, and run commands you approve there. Nothing is allowed until you allow it, and all of it ends by itself.",
  ],
};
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
