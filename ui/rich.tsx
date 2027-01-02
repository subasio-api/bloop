// What people type, as they meant it: bold, italic, code, quotes and web
// addresses. Everything else stays exactly the words that were written; no
// HTML is ever made from them.
import type { ReactNode } from "react";

export type Piece =
  | string
  | { is: "bold" | "italic" | "strike"; in: Piece[] }
  | { is: "code"; text: string }
  | { is: "call"; text: string }
  | { is: "link"; to: string; text: string };
export type Block =
  { is: "words" | "quote"; in: Piece[] } | { is: "code"; text: string };

/** The address behind what was typed, if it is an ordinary web page. One with
 *  a name in front of the host only looks like another one. */
export function address(typed: string): string | undefined {
  try {
    const u = new URL(typed);
    return /^https?:$/.test(u.protocol) && !u.username && !u.password
      ? u.href
      : undefined;
  } catch {
    return undefined;
  }
}
/** Without the full stop or bracket that ends the sentence, not the link. */
const trimmed = (url: string) => {
  let s = url;
  for (;;) {
    const last = s.at(-1)!;
    if (/[.,!?;:'"*~]/.test(last)) s = s.slice(0, -1);
    else if (last === ")" && s.split(")").length > s.split("(").length)
      s = s.slice(0, -1);
    else return s;
  }
};
// No look-behind: an older Safari refuses the whole page over it.
const MARKS =
  /`([^`\n]+)`|\*\*(\S(?:[^\n]*?\S)?)\*\*|~~(\S(?:[^\n]*?\S)?)~~|\*([^\s*](?:[^*\n]*[^\s*])?)\*(?![\w*])|_([^\s_](?:[^_\n]*[^\s_])?)_(?!\w)|(https?:\/\/[^\s<>]+)/;
export function pieces(text: string): Piece[] {
  const out: Piece[] = [];
  const word = (s: string) => {
    if (!s) return;
    if (typeof out.at(-1) === "string") out.push((out.pop() as string) + s);
    else out.push(s);
  };
  let rest = text;
  while (rest) {
    const m = MARKS.exec(rest);
    if (!m) {
      word(rest);
      break;
    }
    const [whole, code, bold, strike, star, line, url] = m;
    // In the middle of a word it is part of a name, such as a_file_name.
    const before =
      m.index > 0
        ? rest[m.index - 1]
        : typeof out.at(-1) === "string"
          ? (out.at(-1) as string).at(-1)!
          : "";
    if ((star || line) && /[\w*]/.test(before)) {
      word(rest.slice(0, m.index + 1));
      rest = rest.slice(m.index + 1);
      continue;
    }
    word(rest.slice(0, m.index));
    let took = whole.length;
    if (code) out.push({ is: "code", text: code });
    else if (bold) out.push({ is: "bold", in: pieces(bold) });
    else if (strike) out.push({ is: "strike", in: pieces(strike) });
    else if (star || line) out.push({ is: "italic", in: pieces(star ?? line) });
    else {
      const shown = trimmed(url);
      const to = address(shown);
      took = shown.length;
      if (to) out.push({ is: "link", to, text: shown });
      else word(shown);
    }
    rest = rest.slice(m.index + took);
  }
  return out;
}
/** The `@name`s of these people, taken out of the words. `names` has the longest
 *  first, so that Ann Lee is not called Ann. */
export function called(all: Piece[], names: string[]): Piece[] {
  if (!names.length) return all;
  return all.flatMap((p): Piece[] => {
    if (typeof p !== "string")
      return "in" in p ? [{ ...p, in: called(p.in, names) }] : [p];
    const out: Piece[] = [];
    let from = 0;
    for (let i = p.indexOf("@"); i >= 0; i = p.indexOf("@", i + 1)) {
      if (i > 0 && /[\p{L}\p{N}]/u.test(p[i - 1])) continue;
      const rest = p.slice(i + 1).toLowerCase();
      const name = names.find(
        (n) =>
          rest.startsWith(n.toLowerCase()) &&
          !/^[\p{L}\p{N}]/u.test(rest.slice(n.length)),
      );
      if (!name) continue;
      if (i > from) out.push(p.slice(from, i));
      from = i + 1 + name.length;
      out.push({ is: "call", text: p.slice(i, from) });
    }
    if (from < p.length) out.push(p.slice(from));
    return out;
  });
}
export function blocks(text: string): Block[] {
  const out: Block[] = [];
  text.split(/```(?:[\w+-]*\n)?([\s\S]+?)```/).forEach((part, i) => {
    if (i % 2) return out.push({ is: "code", text: part.replace(/\n$/, "") });
    // The line breaks around a block of code belong to the block.
    if (i) part = part.replace(/^\n/, "");
    let lines: string[] = [];
    let quoted = false;
    const end = () => {
      if (lines.length)
        out.push({
          is: quoted ? "quote" : "words",
          in: pieces(lines.join("\n")),
        });
      lines = [];
    };
    if (!part) return;
    for (const line of part.split("\n")) {
      const q = /^> ?(?=\S)/.exec(line);
      if (!!q !== quoted) end();
      quoted = !!q;
      lines.push(q ? line.slice(q[0].length) : line);
    }
    end();
  });
  return out;
}
/** Up to three emoji and nothing else are shown large. */
/** The words alone, for one line that names a message. */
export function plain(text: string): string {
  const words = (all: Piece[]): string =>
    all
      .map((p) =>
        typeof p === "string" ? p : "in" in p ? words(p.in) : p.text,
      )
      .join("");
  return blocks(text)
    .map((b) => (b.is === "code" ? b.text : words(b.in)))
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
}
export const onlyEmoji = (text: string) =>
  /^(?:(?:\p{Regional_Indicator}{2}|\p{Extended_Pictographic}(?:\uFE0F|\p{Emoji_Modifier}|\u200D\p{Extended_Pictographic})*)\s*){1,3}$/u.test(
    text.trim(),
  );

export function Rich({
  text,
  open,
  names = [],
}: {
  text: string;
  /** Who can be called with `@` here. */
  names?: string[];
  /** Opens a web address. Without it the browser does that itself. */
  open?: (url: string) => void;
}) {
  const show = (all: Piece[]): ReactNode =>
    all.map((p, i) => {
      if (typeof p === "string") return p;
      switch (p.is) {
        case "bold":
          return <strong key={i}>{show(p.in)}</strong>;
        case "italic":
          return <em key={i}>{show(p.in)}</em>;
        case "strike":
          return <s key={i}>{show(p.in)}</s>;
        case "code":
          return <code key={i}>{p.text}</code>;
        case "call":
          return (
            <span key={i} className="call-name">
              {p.text}
            </span>
          );
        case "link":
          return (
            <a
              key={i}
              href={p.to}
              target="_blank"
              rel="noopener noreferrer"
              onClick={
                open &&
                ((e) => {
                  e.preventDefault();
                  open(p.to);
                })
              }
            >
              {p.text}
            </a>
          );
      }
    });
  return (
    <div className={onlyEmoji(text) ? "rich jumbo" : "rich"}>
      {blocks(text).map((b, i) =>
        b.is === "code" ? (
          <pre key={i} tabIndex={0}>
            {b.text}
          </pre>
        ) : b.is === "quote" ? (
          <q key={i}>{show(called(b.in, names))}</q>
        ) : (
          <p key={i}>{show(called(b.in, names))}</p>
        ),
      )}
    </div>
  );
}
