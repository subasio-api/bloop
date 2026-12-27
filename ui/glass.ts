// Draws a window of another computer, on a computer and on a phone. What
// arrives is made by `crates/protocol/src/screen.rs`: moving pictures as H.264,
// which the browser decodes, and tiles of exact points for what stands still.
//
// A tile never goes back: a picture draws one only if it is newer than what the
// tile shows, and exact points count until a newer picture says otherwise.
import type { Mode } from "./call-words";

export const SAID = 0;
export const PICTURE = 1;
export const EXACT = 2;
/** Added for this computer's own picture of what it shows. */
export const OWN = 4;
const TILE = 64;
/** How long a pointer or a line stays. */
export const FADES = 3000;

export type Mark = { x: number; y: number; ink: boolean; begins: boolean };
export type Up =
  | { say: "anew"; all: boolean }
  | ({ say: "mark" } & Mark)
  | { say: "touch"; touch: object };
type Down =
  | { say: "open"; app: string; title: string }
  | { say: "mode"; mode: Mode }
  | { say: "hidden"; on: boolean }
  | { say: "held"; why: string }
  | ({ say: "mark" } & Mark)
  | { say: "over"; why: string };

/** The name a decoder has for this stream, from its first unit. */
export function codecOf(h264: Uint8Array): string | undefined {
  for (let i = 0; i + 6 < h264.length; i++)
    if (
      !h264[i] &&
      !h264[i + 1] &&
      h264[i + 2] === 1 &&
      (h264[i + 3] & 31) === 7
    )
      return `avc1.${[4, 5, 6]
        .map((k) => h264[i + k].toString(16).padStart(2, "0"))
        .join("")}`;
}

export class Glass {
  app = "";
  title = "";
  mode: Mode = "moving";
  hidden = false;
  held = "";
  /** Why it ended, once it has. */
  over?: string;
  /** Whether anything was drawn yet. */
  drawn = false;
  /** False when this browser cannot decode what moves. */
  moves = typeof VideoDecoder === "function";
  readonly canvas = document.createElement("canvas");
  readonly marks = document.createElement("canvas");
  private pen = this.canvas.getContext("2d", { alpha: false })!;
  /** For each tile the number of what it shows, and whether that is exact. */
  private stamps: number[] = [];
  private decoder?: VideoDecoder;
  private codec = "";
  /** Nothing can be decoded until a picture that needs none before it. */
  private lost = true;
  /** Times the decoder gave up without having shown anything since. */
  private failed = 0;
  private waiting = new Map<number, Uint8Array>();
  private ink: (Mark & { at: number })[] = [];
  private frame = 0;
  private closed = false;

  constructor(
    private say: (up: Up) => void,
    private changed: () => void,
  ) {}

  take(kind: number, m: Uint8Array<ArrayBuffer>) {
    if (this.closed) return;
    if (kind === SAID)
      this.hear(JSON.parse(new TextDecoder().decode(m)) as Down);
    else if (kind === PICTURE) this.picture(m);
    else if (kind === EXACT) this.exact(m);
  }
  private hear(d: Down) {
    if (d.say === "open") {
      [this.app, this.title] = [d.app, d.title];
      this.over = undefined;
      this.hidden = false;
      this.held = "";
      this.mode = "moving";
      this.wipe();
    } else if (d.say === "mode") this.mode = d.mode;
    else if (d.say === "hidden") {
      this.hidden = d.on;
      if (d.on) this.wipe();
    } else if (d.say === "held") this.held = d.why;
    else if (d.say === "mark") return this.mark(d);
    else if (d.say === "over") {
      this.over = d.why;
      this.wipe();
    }
    this.changed();
  }
  /** Nothing of a window stays on the page once it is not shown any more. */
  private wipe() {
    this.stamps = [];
    this.waiting.clear();
    this.lost = true;
    this.drawn = false;
    this.canvas.width = this.canvas.height = 0;
    this.ink = [];
  }
  private fit(w: number, h: number) {
    if (this.canvas.width === w && this.canvas.height === h) return;
    [this.canvas.width, this.canvas.height] = [w, h];
    [this.marks.width, this.marks.height] = [w, h];
    this.stamps = Array(Math.ceil(w / TILE) * Math.ceil(h / TILE)).fill(-1);
    this.changed();
  }
  private show() {
    if (this.drawn) return;
    this.drawn = true;
    this.changed();
  }
  private picture(m: Uint8Array<ArrayBuffer>) {
    const v = new DataView(m.buffer, m.byteOffset, m.byteLength);
    const [n, anew, w, h] = [
      v.getUint32(0),
      m[4] === 1,
      v.getUint16(5),
      v.getUint16(7),
    ];
    const bits = Math.ceil((Math.ceil(w / TILE) * Math.ceil(h / TILE)) / 8);
    if (!this.moves || this.hidden || this.over !== undefined) return;
    if (this.lost && !anew) return;
    const h264 = m.slice(9 + bits);
    if (anew) {
      const codec = codecOf(h264);
      if (!codec) return;
      if (!this.decoder || codec !== this.codec || this.lost) {
        this.stop();
        this.codec = codec;
        const mine = new VideoDecoder({
          output: (f) => {
            if (this.decoder === mine) this.draw(f);
            f.close();
          },
          error: () => this.decoder === mine && this.stumble(),
        });
        this.decoder = mine;
        try {
          mine.configure({ codec, optimizeForLatency: true });
        } catch {
          return this.stumble();
        }
      }
      this.lost = false;
    }
    // The head goes with it until it is decoded.
    this.waiting.set(n, m.slice(0, 9 + bits));
    try {
      this.decoder!.decode(
        new EncodedVideoChunk({
          type: anew ? "key" : "delta",
          timestamp: n,
          data: h264,
        }),
      );
    } catch {
      this.stumble();
    }
  }
  /** The decoder gave up. Ask for a picture it can begin with. */
  private stumble() {
    this.stop();
    // Asking again and again would only fill the line. Exact points still come.
    if (++this.failed >= 3) {
      this.moves = false;
      return this.changed();
    }
    if (!this.lost) this.say({ say: "anew", all: false });
    this.lost = true;
  }
  private stop() {
    const old = this.decoder;
    this.decoder = undefined;
    this.waiting.clear();
    if (old && old.state !== "closed") old.close();
  }
  private draw(f: VideoFrame) {
    this.failed = 0;
    const n = f.timestamp;
    const head = this.waiting.get(n);
    for (const k of this.waiting.keys()) if (k <= n) this.waiting.delete(k);
    if (!head) return;
    const v = new DataView(head.buffer, head.byteOffset);
    const [w, h] = [v.getUint16(5), v.getUint16(7)];
    this.fit(w, h);
    const across = Math.ceil(w / TILE);
    this.pen.save();
    this.pen.beginPath();
    let any = false;
    for (let i = 0; i < this.stamps.length; i++)
      if ((head[9 + (i >> 3)] >> (i & 7)) & 1 && n > this.stamps[i]) {
        this.stamps[i] = n;
        this.pen.rect(
          (i % across) * TILE,
          Math.floor(i / across) * TILE,
          TILE,
          TILE,
        );
        any = true;
      }
    if (any) {
      this.pen.clip();
      this.pen.drawImage(f, 0, 0);
    }
    this.pen.restore();
    this.show();
  }
  private exact(m: Uint8Array<ArrayBuffer>) {
    if (this.hidden || this.over !== undefined) return;
    const v = new DataView(m.buffer, m.byteOffset, m.byteLength);
    const [after, w, h, count] = [
      v.getUint32(0),
      v.getUint16(4),
      v.getUint16(6),
      v.getUint16(8),
    ];
    this.fit(w, h);
    const across = Math.ceil(w / TILE);
    let at = 10;
    for (let k = 0; k < count; k++) {
      const i = v.getUint16(at);
      const [x, y] = [(i % across) * TILE, Math.floor(i / across) * TILE];
      const [tw, th] = [Math.min(TILE, w - x), Math.min(TILE, h - y)];
      const points = m.subarray(at + 2, at + 2 + tw * th * 4);
      at += 2 + tw * th * 4;
      if (this.stamps[i] > after) continue;
      this.stamps[i] = after;
      this.pen.putImageData(
        new ImageData(new Uint8ClampedArray(points), tw, th),
        x,
        y,
      );
    }
    this.show();
  }

  /** Somebody points or draws. It fades and is kept nowhere. */
  mark(m: Mark) {
    this.ink.push({ ...m, at: performance.now() });
    if (this.ink.length > 4000) this.ink.splice(0, 1000);
    this.frame ||= requestAnimationFrame(this.fade);
  }
  /** How many marks are still to be seen. */
  get marked() {
    return this.ink.length;
  }
  private fade = () => {
    this.frame = 0;
    const now = performance.now();
    this.ink = this.ink.filter((m) => now - m.at < FADES);
    const { width: w, height: h } = this.marks;
    const pen = this.marks.getContext("2d")!;
    pen.clearRect(0, 0, w, h);
    const thick = Math.max(3, Math.min(w, h) / 160);
    pen.lineCap = "round";
    pen.strokeStyle = pen.fillStyle = "#e5484d";
    const at = (m: Mark) => [(m.x / 65535) * w, (m.y / 65535) * h] as const;
    this.ink.forEach((m, i) => {
      pen.globalAlpha = 1 - (now - m.at) / FADES;
      const last = this.ink[i - 1];
      if (m.ink && last?.ink && !m.begins) {
        pen.lineWidth = thick;
        pen.beginPath();
        pen.moveTo(...at(last));
        pen.lineTo(...at(m));
        pen.stroke();
      }
    });
    const point = this.ink.at(-1);
    if (point && !point.ink) {
      pen.globalAlpha = 1 - (now - point.at) / FADES;
      pen.beginPath();
      pen.arc(...at(point), thick * 3, 0, Math.PI * 2);
      pen.fill();
    }
    if (this.ink.length && !this.closed)
      this.frame = requestAnimationFrame(this.fade);
  };
  close() {
    this.closed = true;
    this.stop();
    cancelAnimationFrame(this.frame);
    this.wipe();
  }
}
