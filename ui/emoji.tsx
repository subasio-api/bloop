// A small choice of emoji with words to find them by. Any other one can be
// typed with the system's own keyboard.
import { useLayoutEffect, useRef, useState } from "react";

/** One press away on every message. */
export const QUICK = ["👍", "❤️", "😂"];
const ALL: [string, string][] = `
👍 thumbs up yes good|👎 thumbs down no bad|❤️ heart love|🔥 fire hot|🎉 party celebrate|🙏 thanks please pray|👏 clap well done|💯 hundred perfect
😂 laugh tears joy|🤣 rolling laugh|😄 smile happy|😊 blush smile|😍 love eyes|🥰 loved hearts|😘 kiss|😎 cool sunglasses
🙂 slight smile|😉 wink|🤔 thinking hmm|🤨 suspicious eyebrow|😐 neutral|🙄 eye roll|😅 sweat phew|😬 grimace awkward
😢 cry sad|😭 sob crying|😤 huff|😡 angry mad|🤯 mind blown|😱 scream shock|😮 wow surprised|😴 sleep tired
🥳 party face birthday|🤩 star eyes|🤗 hug|🤝 deal handshake|👋 wave hello bye|✌️ peace|🤞 fingers crossed luck|👌 ok fine
💪 strong muscle|🙌 hooray hands|👀 eyes looking|🫡 salute yes sir|🤷 shrug dunno|🤦 facepalm|🧠 brain smart|💀 dead skull
✅ done check yes|❌ no cross wrong|⚠️ warning careful|❓ question|❗ important|💡 idea|📌 pin|📎 clip file
🚀 rocket launch ship|⭐ star|✨ sparkles new|⏰ time alarm late|📅 calendar date|☕ coffee break|🍕 pizza food|🍻 beer cheers
🎮 game play|🎧 headphones music listen|🎬 film movie|💻 computer laptop|📱 phone|🔒 locked private|🐛 bug|🌍 world`
  .trim()
  .split(/[\n|]/)
  .map((s) => [s.slice(0, s.indexOf(" ")), s.slice(s.indexOf(" ") + 1)]);

export function EmojiPicker({
  at,
  pick,
  close,
}: {
  /** The button it belongs to. */
  at: HTMLElement | null;
  pick: (emoji: string) => void;
  close: () => void;
}) {
  const [typed, setTyped] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const over = useRef(close);
  over.current = close;
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // Above everything, and closed by a press beside it or by Escape. Where
    // that is not known yet it is an ordinary box that a press closes.
    el.showPopover?.();
    const [r, me] = [at?.getBoundingClientRect(), el.getBoundingClientRect()];
    if (r) {
      const fit = (v: number, most: number) =>
        `${Math.max(8, Math.min(v, most - 8))}px`;
      const above = r.top - me.height - 8;
      el.style.left = fit(r.right - me.width, innerWidth - me.width);
      el.style.top = fit(
        above > 8 ? above : r.bottom + 8,
        innerHeight - me.height,
      );
    }
    el.querySelector("input")?.focus({ preventScroll: true });
    const away = (e: Event) =>
      !el.contains(e.target as Node) &&
      !at?.contains(e.target as Node) &&
      over.current();
    const toggled = (e: Event) =>
      (e as ToggleEvent).newState === "closed" && over.current();
    el.addEventListener("toggle", toggled);
    document.addEventListener("pointerdown", away);
    return () => {
      el.removeEventListener("toggle", toggled);
      document.removeEventListener("pointerdown", away);
      at?.focus({ preventScroll: true });
    };
  }, []);
  const words = typed.trim().toLowerCase().split(/\s+/);
  const some = ALL.filter(([, name]) =>
    words.every((w) => name.split(" ").some((n) => n.startsWith(w))),
  );
  return (
    <div
      className="emoji"
      ref={box}
      popover="auto"
      role="dialog"
      aria-label="Emoji"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          close();
        }
      }}
    >
      <input
        type="search"
        aria-label="Find an emoji"
        placeholder="Find an emoji"
        value={typed}
        onChange={(e) => setTyped(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && some[0]) {
            e.preventDefault();
            pick(some[0][0]);
          }
        }}
      />
      <div>
        {some.map(([emoji, name]) => (
          <button
            type="button"
            key={emoji}
            title={name}
            aria-label={`${emoji} ${name}`}
            onClick={() => pick(emoji)}
          >
            {emoji}
          </button>
        ))}
        {!some.length && <small>Nothing found.</small>}
      </div>
    </div>
  );
}
