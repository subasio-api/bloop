// Bloop Reach: seeing and using one window of the person's own computer. The
// computer decides about everything here; this only shows it and says what was
// touched.
import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
} from "react";
import { ChevronLeft } from "lucide-react";
import { overWords } from "./call-words";
import type { Seen, Window } from "./far";
import { Glass, type Up } from "./glass";
import { GlassView, placeOf } from "./glass-view";

/** A finger that stayed about there is a click, and a long one the other
    button. One that moved scrolls. */
const STAYS = 8;
const LONG = 500;

type Touch = Record<string, unknown>;
export class Fingers {
  private from?: { x: number; y: number; at: number };
  private last = { x: 0, y: 0 };
  private scrolls = false;
  constructor(
    private place: (e: { clientX: number; clientY: number }) => {
      x: number;
      y: number;
    },
    /** Points of the window for one point of the page. */
    private scale: () => number,
    private touch: (t: Touch) => void,
  ) {}
  down(e: { clientX: number; clientY: number }, now: number) {
    this.from = { x: e.clientX, y: e.clientY, at: now };
    this.last = { x: e.clientX, y: e.clientY };
    this.scrolls = false;
  }
  move(e: { clientX: number; clientY: number }) {
    if (!this.from) return;
    const far = Math.hypot(e.clientX - this.from.x, e.clientY - this.from.y);
    this.scrolls ||= far > STAYS;
    if (!this.scrolls) return;
    const by = (d: number) =>
      Math.max(-2000, Math.min(2000, Math.round(d * this.scale())));
    const [dx, dy] = [by(e.clientX - this.last.x), by(e.clientY - this.last.y)];
    if (!dx && !dy) return;
    this.last = { x: e.clientX, y: e.clientY };
    const { x, y } = this.place({ clientX: this.from.x, clientY: this.from.y });
    this.touch({ do: "scroll", x, y, dx, dy });
  }
  up(now: number) {
    const from = this.from;
    this.from = undefined;
    if (!from || this.scrolls) return;
    const at = this.place({ clientX: from.x, clientY: from.y });
    const right = now - from.at >= LONG;
    for (const down of [true, false])
      this.touch({ do: "press", ...at, down, right });
  }
  cancel() {
    this.from = undefined;
  }
}

const KEYS = [
  ["Enter", "enter"],
  ["Esc", "escape"],
  ["Tab", "tab"],
  ["Delete", "backspace"],
  ["←", "left"],
  ["↑", "up"],
  ["↓", "down"],
  ["→", "right"],
] as const;
const COMBINED = [
  ["Undo", "z"],
  ["Copy", "c"],
  ["Paste", "v"],
  ["Save", "s"],
] as const;
const NAMES: Record<string, string> = {
  "←": "Left",
  "↑": "Up",
  "↓": "Down",
  "→": "Right",
};

export function WindowPage({
  name,
  see,
  window: shown,
  back,
  over,
  beside,
  note,
}: {
  /** The computer it is on. */
  name: string;
  see(
    window: number,
    page: (m: Uint8Array<ArrayBuffer>) => void,
  ): Promise<Seen>;
  window: Window;
  back(): void;
  /** Over the picture, once there is one. It takes no taps. */
  over?: ReactNode;
  /** Between the picture and the keys. */
  beside?: ReactNode;
  note?: string;
}) {
  const [, redraw] = useState(0);
  const [glass, setGlass] = useState<Glass>();
  const [text, setText] = useState("");
  const [problem, setProblem] = useState("");
  const say = useRef<(up: Up) => void>(() => {});
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    title.current?.focus();
    let ended = false;
    let line: Seen | undefined;
    const g = new Glass(
      (up) => line?.say(JSON.stringify(up)),
      () => {
        redraw((n) => n + 1);
        if (g.over !== undefined && !ended)
          setProblem(
            overWords(g.over, name) ||
              "The picture ended. Go back and choose the window again.",
          );
      },
    );
    say.current = (up) => line?.say(JSON.stringify(up));
    setGlass(g);
    see(shown.id, (m) => !ended && g.take(m[0], m.subarray(1)))
      .then((l) => (ended ? l.free() : (line = l)))
      .catch((e) => ended || setProblem(overWords((e as Error).message, name)));
    return () => {
      ended = true;
      say.current = () => {};
      line?.free();
      g.close();
    };
  }, [shown.id]);
  const touch = (t: Touch) => say.current({ say: "touch", touch: t });
  const press = (key: string, main = false) => {
    for (const down of [true, false])
      touch({ do: "key", key, down, with: { main, shift: false, alt: false } });
  };
  const fingers = useRef<Fingers>(undefined);
  if (glass)
    fingers.current ??= new Fingers(
      (e) => placeOf(e, glass.canvas),
      () =>
        glass.canvas.width / (glass.canvas.getBoundingClientRect().width || 1),
      touch,
    );
  const on = (f: (e: PointerEvent) => void) => (e: PointerEvent) => {
    if (glass?.drawn) f(e);
  };
  return (
    <div className="window-page">
      <div className="line">
        <button
          className="icon"
          aria-label="Back to the computer"
          onClick={back}
        >
          <ChevronLeft />
        </button>
        <h1 className="grow clip" ref={title} tabIndex={-1}>
          {shown.title || shown.app}
        </h1>
      </div>
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {glass && !problem && (
        <>
          <GlassView glass={glass} name={name}>
            <div
              className="fingers"
              role="application"
              aria-label={`Use the window on ${name}`}
              onPointerDown={on((e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                fingers.current!.down(e, performance.now());
              })}
              onPointerMove={on((e) => fingers.current!.move(e))}
              onPointerUp={on(() => fingers.current!.up(performance.now()))}
              onPointerCancel={() => fingers.current?.cancel()}
              onContextMenu={(e) => e.preventDefault()}
            />
            {glass.drawn && over}
          </GlassView>
          {beside}
          <form
            className="typed"
            onSubmit={(e) => {
              e.preventDefault();
              if (!text) return;
              touch({ do: "text", text });
              setText("");
            }}
          >
            <input
              type="text"
              aria-label="Type in the window"
              placeholder="Type in the window"
              autoCapitalize="none"
              autoCorrect="off"
              autoComplete="off"
              spellCheck={false}
              maxLength={500}
              value={text}
              onChange={(e) => setText(e.target.value)}
            />
            <button className="primary" disabled={!text}>
              Type it
            </button>
          </form>
          <div className="keys" role="group" aria-label="Keys">
            {KEYS.map(([label, key]) => (
              <button
                key={key}
                aria-label={NAMES[label]}
                onClick={() => press(key)}
              >
                {label}
              </button>
            ))}
            {COMBINED.map(([label, key]) => (
              <button key={key} onClick={() => press(key, true)}>
                {label}
              </button>
            ))}
          </div>
          <small>
            Tap to click, hold for the other button, drag to scroll. Whoever is
            at {name} takes over by moving the mouse.
            {note && ` ${note}`}
          </small>
        </>
      )}
    </div>
  );
}
