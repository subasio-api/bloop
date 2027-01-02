// Which microphone and speakers, how loud, and when one is heard. Opens the
// microphone only while the person tests it.
import { useEffect, useRef, useState } from "react";
import { Mic, Square } from "lucide-react";
import { cmd } from "./api";
import { explain } from "./format";
import type { Model } from "./model";

type Named = { id: string; name: string };
type Devices = { mics: Named[]; speakers: Named[] };
export type SoundChoice = {
  mic?: string | null;
  speakers?: string | null;
  raw?: boolean;
  key?: string | null;
};

const MAC = navigator.platform.startsWith("Mac");
const NAMES: Record<string, string> = {
  Control: MAC ? "⌃" : "Ctrl",
  Alt: MAC ? "⌥" : "Alt",
  Shift: MAC ? "⇧" : "Shift",
  Super: MAC ? "⌘" : "Windows",
  Backquote: "`",
};
/** A key as people read it. */
export const keyName = (key: string) =>
  key
    .split("+")
    .map((k) => NAMES[k] ?? k.replace(/^(Key|Digit|Arrow)/, ""))
    .join(MAC ? " " : " + ");
/** What was pressed, as the core knows it. Empty while only Shift and the like
    are held, `undefined` for one that people type with. */
export function pressed(
  e: Pick<
    KeyboardEvent,
    "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
  >,
): string | undefined {
  if (/^(Control|Alt|Shift|Meta|OS|Caps|Fn)/.test(e.code) || !e.code) return "";
  const held = [
    e.ctrlKey && "Control",
    e.altKey && "Alt",
    e.shiftKey && "Shift",
    e.metaKey && "Super",
  ].filter(Boolean);
  // Shift alone still types.
  const types = !held.length || (held.length === 1 && e.shiftKey);
  if (types && !/^F\d+$/.test(e.code)) return undefined;
  return [...held, e.code].join("+");
}
/** From very quiet to as loud as it goes, as ears hear it. */
export const shown = (level: number) =>
  Math.max(0, Math.min(1, 1 + Math.log10(Math.max(level, 1e-6) / 0.3) / 2.2));

export function SoundDialog({ app }: { app: Model }) {
  return app.modal === "Sound" ? <Sound app={app} /> : null;
}
function Sound({ app }: { app: Model }) {
  const chosen: SoundChoice = app.prefs?.sound ?? {};
  const [devices, setDevices] = useState<Devices>();
  const [catching, setCatching] = useState(false);
  const [hint, setHint] = useState("");
  const [tests, setTests] = useState(false);
  const [level, setLevel] = useState<{ level: number; mic: boolean } | null>();
  const alive = useRef(true);
  const talking =
    app.snap?.call?.now?.state === "talking" || !!app.snap?.call?.room?.open;
  const ask = <T,>(what: object) => cmd<T>("sound", JSON.stringify(what));
  const choose = async (change: SoundChoice) => {
    try {
      await ask({
        do: "choose",
        mic: chosen.mic ?? null,
        speakers: chosen.speakers ?? null,
        raw: !!chosen.raw,
        key: chosen.key ?? null,
        ...change,
      });
      setHint("");
    } catch (e) {
      setHint(explain(e));
    }
    await app.refresh().catch(() => {});
  };
  useEffect(() => {
    alive.current = true;
    // A headset that was just plugged in appears by itself.
    const look = () =>
      ask<Devices>({ do: "look" })
        .then((d) => alive.current && setDevices(d))
        .catch((e) => alive.current && setHint(explain(e)));
    void look();
    const again = setInterval(look, 4000);
    return () => {
      alive.current = false;
      clearInterval(again);
      void ask({ do: "test", on: false }).catch(() => {});
    };
  }, []);
  const listens = tests || talking;
  useEffect(() => {
    if (!listens) return setLevel(undefined);
    const t = setInterval(
      () =>
        ask<{ level: number; mic: boolean } | null>({ do: "level" })
          .then((l) => {
            if (!alive.current) return;
            setLevel(l);
            // It ended by itself, for example because somebody called.
            if (!l) setTests(false);
          })
          .catch(() => {}),
      80,
    );
    return () => clearInterval(t);
  }, [listens]);
  useEffect(() => {
    if (!catching) return;
    const take = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return setCatching(false);
      const key = pressed(e);
      if (key === "") return;
      if (key === undefined)
        return setHint(
          "You type with that key. Choose one like F8, or one together with " +
            (MAC ? "⌃, ⌥ or ⌘." : "Ctrl or Alt."),
        );
      setCatching(false);
      void choose({ key });
    };
    window.addEventListener("keydown", take, true);
    return () => window.removeEventListener("keydown", take, true);
  });
  const select = (
    label: string,
    all: Named[] | undefined,
    now: string | null | undefined,
    set: (id: string | null) => unknown,
  ) => (
    <label>
      {label}
      <select
        aria-label={label}
        value={now ?? ""}
        disabled={!all}
        onChange={(e) => set(e.target.value || null)}
      >
        <option value="">Same as computer</option>
        {all?.map((d) => (
          <option key={d.id} value={d.id}>
            {d.name}
          </option>
        ))}
        {now && all && !all.some((d) => d.id === now) && (
          <option value={now}>Not connected right now</option>
        )}
      </select>
    </label>
  );
  return (
    <div className="sound">
      {select("Microphone", devices?.mics, chosen.mic, (mic) =>
        choose({ mic }),
      )}
      <div className="line">
        <div
          className="meter"
          role="meter"
          aria-label="How loud you are"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(shown(level?.level ?? 0) * 100)}
        >
          <i style={{ width: `${shown(level?.level ?? 0) * 100}%` }} />
        </div>
        {!talking && (
          <button
            onClick={() =>
              ask({ do: "test", on: !tests })
                .then(() => {
                  setTests(!tests);
                  setHint("");
                })
                .catch((e) => setHint(explain(e)))
            }
          >
            {tests ? <Square /> : <Mic />}
            {tests ? "Stop" : "Test"}
          </button>
        )}
      </div>
      <small role="status">
        {level && !level.mic
          ? "Bloop hears no microphone. Connect one, or allow Bloop to use it in the settings of this computer."
          : tests
            ? "Say something. You hear yourself as others do."
            : talking
              ? "This is how loud you are right now."
              : "The test is only for you. Nobody hears it."}
      </small>
      {select("Speakers", devices?.speakers, chosen.speakers, (speakers) =>
        choose({ speakers }),
      )}
      <label>
        Remove echo and noise
        <input
          type="checkbox"
          checked={!chosen.raw}
          onChange={(e) => choose({ raw: !e.target.checked })}
        />
      </label>
      <small>
        Turn it off only with headphones, for music or a studio microphone.
      </small>
      <label>
        Talk only while a key is held
        <input
          type="checkbox"
          checked={!!chosen.key || catching}
          onChange={(e) => {
            setHint("");
            if (e.target.checked) setCatching(true);
            else {
              setCatching(false);
              if (chosen.key) void choose({ key: null });
            }
          }}
        />
      </label>
      {(chosen.key || catching) && (
        <div className="line">
          <small className="grow">
            {catching
              ? "Press the key now, or Escape."
              : "Works in every program while Bloop runs."}
          </small>
          <button onClick={() => setCatching(!catching)}>
            {catching ? "…" : keyName(chosen.key!)}
          </button>
        </div>
      )}
      {hint && <small role="alert">{hint}</small>}
    </div>
  );
}
