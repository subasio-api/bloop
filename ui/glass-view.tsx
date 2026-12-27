// The picture of a window, on a computer and on a phone, with what is said
// about it. Pointing and drawing go to whoever shows it, and fade.
import { useEffect, useRef, type PointerEvent, type ReactNode } from "react";
import { heldWords, weakWords } from "./call-words";
import type { Glass, Mark } from "./glass";

/** Where on the picture, from 0 to 65535. */
export function placeOf(e: { clientX: number; clientY: number }, on: Element) {
  const box = on.getBoundingClientRect();
  const part = (at: number, from: number, long: number) =>
    Math.round(Math.min(Math.max((at - from) / (long || 1), 0), 1) * 65535);
  return {
    x: part(e.clientX, box.left, box.width),
    y: part(e.clientY, box.top, box.height),
  };
}

export function GlassView({
  glass,
  name,
  voice = false,
  own = false,
  draws = false,
  point,
  children,
}: {
  glass: Glass;
  /** The computer it is on. */
  name: string;
  /** Somebody talks beside it. */
  voice?: boolean;
  /** This computer's own window, as others see it. */
  own?: boolean;
  /** A line instead of a pointer. */
  draws?: boolean;
  point?: (m: Mark) => unknown;
  /** Takes the place of pointing, over the picture. */
  children?: ReactNode;
}) {
  const place = useRef<HTMLDivElement>(null);
  const down = useRef(false);
  useEffect(() => {
    const box = place.current!;
    box.prepend(glass.canvas, glass.marks);
    glass.marks.className = "marks";
    return () => {
      glass.canvas.remove();
      glass.marks.remove();
    };
  }, [glass]);
  const mark = (e: PointerEvent, begins: boolean) => {
    if (!point || !glass.drawn) return;
    const m = { ...placeOf(e, glass.canvas), ink: draws, begins };
    glass.mark(m);
    point(m);
  };
  const weak = weakWords(glass.mode, voice);
  const held = heldWords(glass.held, name);
  return (
    <div className="glass-box">
      <div
        className="glass"
        ref={place}
        role="img"
        aria-label={
          own ? "What they see" : `${glass.app || "A window"} on ${name}`
        }
        data-draws={point && draws ? "" : undefined}
        onPointerDown={(e) => {
          if (!point || e.button) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          down.current = true;
          mark(e, true);
        }}
        onPointerMove={(e) => down.current && mark(e, false)}
        onPointerUp={() => (down.current = false)}
        onPointerCancel={() => (down.current = false)}
      >
        {children}
      </div>
      {(glass.hidden || !glass.drawn) && (
        <p role="status">
          {glass.hidden
            ? own
              ? "This window shows something private, so they see nothing. Close that to go on."
              : "Something private is open there, so nothing is shown. It goes on by itself."
            : "Waiting for the picture…"}
        </p>
      )}
      {weak && <small role="status">{weak}</small>}
      {held && <small role="status">{held}</small>}
      {!glass.moves && (
        <small role="status">
          This browser can’t show what moves. What stands still appears.
        </small>
      )}
    </div>
  );
}
