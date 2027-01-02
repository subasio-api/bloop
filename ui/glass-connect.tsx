// The whole screen of another computer of one's own, in a window of this one: the way
// in, the three choices, and what is said before anybody may see all of this one.
import { useSyncExternalStore, useState } from "react";
import { Monitor } from "lucide-react";
import { AWAY, sentence } from "./far";

export type Mode = "automatic" | "game" | "sharp";
const MODES: [Mode, string, string][] = [
  [
    "automatic",
    "Automatic",
    "Good for most things. Fills the screen, which is quicker than a window.",
  ],
  [
    "game",
    "Game",
    "The least delay of all, then speed, then sharpness. Fills the screen.",
  ],
  ["sharp", "Sharp", "Text and color first. Opens in a window."],
];

/** What is heard of a computer while its window is open here. */
type Heard = {
  open?: boolean;
  person?: boolean;
  shut?: string | null;
  /** The networks keep the two apart, and there is no fast lane. */
  slow?: boolean;
  /** From a hand there to the eye here, and how uneven the line is, in ms. */
  delay?: number;
  uneven?: number | null;
};
/** What comes along with the picture. */
type Beside = { sound: boolean; copies: boolean };
/** How this computer sees another one. Missing where it can't. */
export type Whole = {
  /** Tells why it is over, in one word. */
  connect(
    mode: Mode,
    beside: Beside,
    on: (heard: Heard) => void,
  ): Promise<string>;
  end(): void;
};

export const SLOW =
  "The two networks keep these computers apart, so it is slow. Put both in the same Wi-Fi, not a guest one. If you can’t, Settings has other ways.";

type State = Heard & { going: boolean; why: string };
/** By the computer. The window goes on when its page here is closed, so this does. */
const all = new Map<string, State>();
const watching = new Set<() => void>();
const NONE: State = { going: false, why: "" };
const set = (id: string, more: Partial<State>) => {
  all.set(id, { ...(all.get(id) ?? NONE), ...more });
  watching.forEach((f) => f());
};
const watch = (f: () => void) => {
  watching.add(f);
  return () => void watching.delete(f);
};
const words = (why: string, opened: boolean) =>
  why === "closed"
    ? ""
    : why === "away" || !why
      ? opened
        ? "The connection broke. Connect again."
        : AWAY
      : sentence(why);

const KEYS =
  "With Ctrl + Alt + Shift: K closes it, F fills the screen or not, S shows its next screen. Files dropped on it are sent there.";
const open = (name: string, now: Heard) =>
  now.uneven
    ? `The line is uneven by ${now.uneven} ms, and you wait for that. A cable instead of Wi-Fi would help.`
    : `${name} is open in a window of its own${now.delay ? `, ${now.delay} ms behind` : ""}. ${KEYS}`;

async function connect(id: string, whole: Whole, mode: Mode, beside: Beside) {
  set(id, { ...NONE, going: true, open: false });
  let opened = false;
  const heard = (h: Heard) => {
    opened ||= !!h.open;
    set(id, h);
  };
  const why = await whole.connect(mode, beside, heard).catch(() => "away");
  all.set(id, { ...NONE });
  set(id, { why: words(why, opened) });
}

/** On the page of the other computer, once it is unlocked. */
export function GlassConnect({
  id,
  name,
  whole,
  allowed,
}: {
  id: string;
  name: string;
  whole: Whole;
  /** Whether the person there said yes to it. */
  allowed: boolean;
}) {
  const now = useSyncExternalStore(watch, () => all.get(id) ?? NONE);
  const [mode, setMode] = useState<Mode>("automatic");
  const [sound, setSound] = useState(true);
  const [copies, setCopies] = useState(true);
  if (!allowed && !now.going)
    return (
      <section className="glass-way" aria-label="Whole screen">
        <div>
          <strong>Use its whole screen</strong>
          <small>
            On {name}, open Bloop, go to Reach, choose Details beside this
            computer, then Allow the whole screen.
          </small>
        </div>
      </section>
    );
  const about = MODES.find(([m]) => m === mode)!;
  return (
    <section className="glass-way" aria-label="Whole screen">
      <div>
        <strong>Use its whole screen</strong>
        {now.going ? (
          <small role="status">
            {!now.open
              ? "Connecting… Ctrl + Alt + Shift + F switches to a window and back, K instead of F closes it."
              : now.person
                ? `Somebody is using ${name} right now. You can go on once they stop.`
                : now.shut || (now.slow && SLOW) || open(name, now)}
          </small>
        ) : now.why ? (
          <small className="bad" role="alert">
            {now.why}
          </small>
        ) : (
          <small>{about[2]}</small>
        )}
      </div>
      {now.going ? (
        <button onClick={() => whole.end()}>Disconnect</button>
      ) : (
        <>
          <div className="glass-beside">
            <label>
              <input
                type="checkbox"
                checked={sound}
                onChange={(e) => setSound(e.target.checked)}
              />
              Sound
            </label>
            <label>
              <input
                type="checkbox"
                checked={copies}
                onChange={(e) => setCopies(e.target.checked)}
              />
              Copy and paste
            </label>
          </div>
          <select
            aria-label="How it should look"
            value={mode}
            onChange={(e) => setMode(e.target.value as Mode)}
          >
            {MODES.map(([m, title]) => (
              <option key={m} value={m}>
                {title}
              </option>
            ))}
          </select>
          <button
            className="primary"
            onClick={() => void connect(id, whole, mode, { sound, copies })}
          >
            <Monitor /> Connect
          </button>
        </>
      )}
    </section>
  );
}

/** At the computer that would be seen: the warning, and the yes. */
export function GlassAllow({
  name,
  allowed,
  uses,
  allow,
}: {
  name: string;
  allowed: boolean;
  /** It is seen and used right now. */
  uses: boolean;
  allow: (yes: boolean) => unknown;
}) {
  return (
    <section className="reach-part" aria-label="The whole screen">
      <h3>The whole screen</h3>
      {allowed ? (
        <>
          <small>
            {uses
              ? `${name} sees and uses this whole computer now. Move the mouse here to take over.`
              : `${name} may see everything on this screen, private windows too, hear what plays, and use the mouse, the keyboard and what you copy.`}
          </small>
          <div className="line">
            <button onClick={() => allow(false)}>Take it back</button>
          </div>
        </>
      ) : (
        <>
          <small>
            <strong>This shows private windows too:</strong> browsers, messages,
            password managers, everything on this screen. {name} could also hear
            what plays here, use what you copy, and use the mouse and keyboard
            as you do. Whoever moves the mouse here takes over.
          </small>
          <div className="line">
            <button onClick={() => allow(true)}>Allow the whole screen</button>
          </div>
        </>
      )}
    </section>
  );
}
