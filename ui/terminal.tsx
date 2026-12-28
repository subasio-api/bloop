// A real terminal, kept on the computer and shown here. Loaded only when somebody
// opens one.
import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import type { Room } from "./room";

/** Keys a phone has no way to press. */
const KEYS: [string, string, string][] = [
  ["Esc", "\x1b", "Escape"],
  ["Tab", "\t", "Tab"],
  ["Ctrl C", "\x03", "Control C, to stop"],
  ["Ctrl D", "\x04", "Control D, to end"],
  ["↑", "\x1b[A", "Up"],
  ["↓", "\x1b[B", "Down"],
  ["←", "\x1b[D", "Left"],
  ["→", "\x1b[C", "Right"],
];
/** How many letters fit, before there is anything to measure. */
export function fits(width: number, height: number) {
  const c = document.createElement("canvas").getContext("2d")!;
  c.font = "13px ui-monospace, Menlo, Consolas, monospace";
  const letter = c.measureText("W".repeat(20)).width / 20 || 8;
  return {
    columns: Math.max(20, Math.min(240, Math.floor((width - 20) / letter))),
    rows: Math.max(8, Math.min(100, Math.floor((height - 16) / 17))),
  };
}

/** The terminal writes its colors into the page as it goes, which the page's own
    rules forbid to everybody. So they are taken from there and put in as a sheet of
    this program, which only code that is already here can do. */
function styles(at: HTMLElement) {
  const sheet = new CSSStyleSheet();
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  const take = () =>
    sheet.replaceSync(
      Array.from(at.querySelectorAll("style"))
        .map((s) => s.textContent)
        .join("\n"),
    );
  take();
  const look = new MutationObserver(take);
  look.observe(at, { childList: true, subtree: true, characterData: true });
  return () => {
    look.disconnect();
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(
      (s) => s !== sheet,
    );
  };
}

export default function TerminalView({
  room,
  block,
  live,
}: {
  room: Room;
  block: string;
  live: boolean;
}) {
  const place = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | undefined>(undefined);
  const running = useRef(live);
  running.current = live;
  useEffect(() => {
    const at = place.current!;
    const t = new Terminal({
      ...fits(at.clientWidth, at.clientHeight),
      fontFamily: "ui-monospace, Menlo, Consolas, monospace",
      fontSize: 13,
      scrollback: 5000,
      theme: { background: "#0b0d10", foreground: "#f2f4f8" },
      // Words from a program are not to be followed or read out as controls.
      allowProposedApi: false,
      linkHandler: { activate: () => {} },
    });
    term.current = t;
    t.open(at);
    const plain = styles(at);
    let next = 0;
    const show = () => {
      const more = room.outFrom(block, next);
      next = more.next;
      if (more.text) t.write(more.text);
    };
    // While what was written before is shown again, the terminal answers questions
    // that programs asked long ago. Nobody typed those answers.
    let old = true;
    show();
    t.write("", () => (old = false));
    const before = room.onOut;
    room.onOut = (id) => {
      before(id);
      if (id === block) show();
    };
    const typed = t.onData((d) => {
      if (old || !running.current) return;
      room.type(block, d);
    });
    let last = "";
    const fit = () => {
      if (!at.clientWidth) return;
      const { rows, columns } = fits(at.clientWidth, at.clientHeight);
      if (`${rows} ${columns}` === last) return;
      last = `${rows} ${columns}`;
      t.resize(columns, rows);
      if (running.current) void room.resize(block, rows, columns);
    };
    fit();
    const sizes = new ResizeObserver(fit);
    sizes.observe(at);
    t.focus();
    return () => {
      room.onOut = before;
      typed.dispose();
      sizes.disconnect();
      plain();
      t.dispose();
    };
  }, [room, block]);
  return (
    <>
      <div className="rm-term" ref={place} aria-label="Terminal" />
      {live && (
        <div className="rm-keys" role="group" aria-label="Keys">
          {KEYS.map(([name, keys, says]) => (
            <button
              key={name}
              type="button"
              aria-label={says}
              // Keeps the phone's keyboard open.
              onPointerDown={(e) => e.preventDefault()}
              onClick={() => {
                room.type(block, keys);
                term.current?.focus();
              }}
            >
              {name}
            </button>
          ))}
        </div>
      )}
    </>
  );
}
