// What a program wrote to a terminal, as lines with colors: enough for commands
// that print, show progress and color their words. A program that draws a whole
// screen belongs in the terminal (terminal.tsx).

export type Style = {
  fg?: string;
  bg?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  under?: boolean;
};
export type Span = { text: string; style: Style };

const PLAIN: Style = {};
/** Named in room.css, so that they fit light and dark. */
const NAMED = "black red green yellow blue magenta cyan white".split(" ");
const named = (n: number) => `var(--ansi-${NAMED[n % 8]})`;
const LINES = 3000;
const WIDEST = 5000;

function color(n: number): string {
  if (n < 16) return named(n);
  if (n >= 232) {
    const v = 8 + (n - 232) * 10;
    return `rgb(${v} ${v} ${v})`;
  }
  const part = (x: number) => (x ? 55 + x * 40 : 0);
  const c = n - 16;
  return `rgb(${part(Math.floor(c / 36))} ${part(Math.floor(c / 6) % 6)} ${part(c % 6)})`;
}
// eslint-disable-next-line no-control-regex
const HIDDEN =
  /[\0-\x1f\x7f-\x9f\xad\u061c\u200b\u200e\u200f\u202a-\u202e\u2060-\u206f\ufeff]/;

type Cell = { c: string; s: Style };
/** Takes text in pieces, torn anywhere, and keeps what would be on the screen. */
export class Screen {
  private lines: Cell[][] = [[]];
  private row = 0;
  private col = 0;
  private style: Style = PLAIN;
  private rest = "";
  /** Lines at the start that are not kept. */
  gone = 0;

  feed(more: string) {
    let text = this.rest + more;
    this.rest = "";
    let i = 0;
    while (i < text.length) {
      const c = text[i];
      if (c === "\x1b") {
        const took = this.escape(text, i);
        if (!took) {
          // Torn: wait for the rest, unless there will be none.
          if (text.length - i < 4096) this.rest = text.slice(i);
          return;
        }
        i += took;
        continue;
      }
      i += this.letter(text, i);
    }
  }
  private letter(text: string, i: number): number {
    const c = String.fromCodePoint(text.codePointAt(i)!);
    if (c === "\n") {
      this.row++;
      // A program without a terminal writes no return of its own.
      this.col = 0;
      this.reach();
    } else if (c === "\r") this.col = 0;
    else if (c === "\b") this.col = Math.max(0, this.col - 1);
    else if (c === "\t") this.put(" ".repeat(8 - (this.col % 8)));
    else if (!HIDDEN.test(c)) this.put(c);
    return c.length;
  }
  private put(text: string) {
    const line = this.lines[this.row];
    for (const c of text) {
      if (this.col >= WIDEST) return;
      while (line.length < this.col) line.push({ c: " ", s: PLAIN });
      line[this.col++] = { c, s: this.style };
    }
  }
  private reach() {
    while (this.lines.length <= this.row) this.lines.push([]);
    const over = this.lines.length - LINES;
    if (over > 0) {
      this.lines.splice(0, over);
      this.row = Math.max(0, this.row - over);
      this.gone += over;
    }
  }
  /** How many letters it took, or 0 while its end is missing. */
  private escape(text: string, at: number): number {
    const kind = text[at + 1];
    if (kind === undefined) return 0;
    if (kind === "]") {
      // eslint-disable-next-line no-control-regex
      const end = /\x07|\x1b\\/g;
      end.lastIndex = at + 2;
      const m = end.exec(text);
      return m ? m.index + m[0].length - at : 0;
    }
    if (kind !== "[")
      return "()#%*+".includes(kind) ? (text[at + 2] ? 3 : 0) : 2;
    let end = at + 2;
    while (end < text.length && !/[@-~]/.test(text[end])) end++;
    if (end >= text.length) return 0;
    this.act(text[end], text.slice(at + 2, end));
    return end + 1 - at;
  }
  private act(what: string, args: string) {
    if (/^[?>=<]/.test(args)) return;
    const n = args.split(/[;:]/).map((x) => parseInt(x, 10) || 0);
    const by = Math.min(n[0] || 1, LINES);
    const line = this.lines[this.row];
    if (what === "m") this.style = styled(this.style, n);
    else if (what === "A") this.row = Math.max(0, this.row - by);
    else if (what === "B") {
      this.row = Math.min(this.row + by, this.lines.length + 100);
      this.reach();
    } else if (what === "C") this.col = Math.min(this.col + by, WIDEST);
    else if (what === "D") this.col = Math.max(0, this.col - by);
    else if (what === "G") this.col = Math.min(by - 1, WIDEST);
    else if (what === "K") {
      if (n[0] === 0) line.length = Math.min(line.length, this.col);
      else if (n[0] === 1)
        for (let i = 0; i < Math.min(this.col + 1, line.length); i++)
          line[i] = { c: " ", s: PLAIN };
      else line.length = 0;
    } else if (what === "J" && n[0] === 0) {
      line.length = Math.min(line.length, this.col);
      this.lines.length = this.row + 1;
    }
  }
  /** The lines as they are now, without empty ones at the end. */
  read(): Span[][] {
    let last = this.lines.length;
    while (last && !this.lines[last - 1].length) last--;
    return this.lines.slice(0, last).map((line) => {
      const spans: Span[] = [];
      for (const { c, s } of line) {
        const before = spans.at(-1);
        if (before && before.style === s) before.text += c;
        else spans.push({ text: c, style: s });
      }
      return spans;
    });
  }
}
function styled(old: Style, n: number[]): Style {
  let s: Style = { ...old };
  for (let i = 0; i < n.length; i++) {
    const x = n[i];
    if (x === 0) s = {};
    else if (x === 1) s.bold = true;
    else if (x === 2) s.dim = true;
    else if (x === 3) s.italic = true;
    else if (x === 4) s.under = true;
    else if (x === 22) s.bold = s.dim = undefined;
    else if (x === 23) s.italic = undefined;
    else if (x === 24) s.under = undefined;
    else if (x === 7)
      [s.fg, s.bg] = [s.bg ?? "var(--panel)", s.fg ?? "var(--ink)"];
    else if (x === 27) [s.fg, s.bg] = [undefined, undefined];
    else if (x >= 30 && x <= 37) s.fg = named(x - 30);
    else if (x >= 90 && x <= 97) s.fg = named(x - 90);
    else if (x >= 40 && x <= 47) s.bg = named(x - 40);
    else if (x >= 100 && x <= 107) s.bg = named(x - 100);
    else if (x === 39) s.fg = undefined;
    else if (x === 49) s.bg = undefined;
    else if (x === 38 || x === 48) {
      let c: string | undefined;
      if (n[i + 1] === 5) {
        c = color(Math.min(n[i + 2] ?? 0, 255));
        i += 2;
      } else if (n[i + 1] === 2) {
        const [r, g, b] = [n[i + 2], n[i + 3], n[i + 4]].map((v) =>
          Math.min(v || 0, 255),
        );
        c = `rgb(${r} ${g} ${b})`;
        i += 4;
      }
      if (x === 38) s.fg = c;
      else s.bg = c;
    }
  }
  return s;
}
/** The whole of it as plain letters, to copy. */
export const plainText = (lines: Span[][]) =>
  lines.map((l) => l.map((s) => s.text).join("")).join("\n");
