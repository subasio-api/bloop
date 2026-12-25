import { useEffect, useRef, useState, type ReactNode } from "react";
import { asking, count, size } from "./flow";

/** The most files listed under "See files"; accepting still takes all of them. */
export const SHOWN = 200;

/** A preview the sending computer made, already checked by the engine:
    the image type read from its bytes, and the bytes in base64. */
export type Thumb = { type: string; data: string };

export type Ask = {
  id: string;
  total?: number;
  message?: string;
  files?: { name: string; size: number; thumb?: Thumb }[];
};

/** The image types a preview may have, and its largest size. The engine
    checks both already; the page checks again before decoding anything. */
const TYPES = new Set(["image/jpeg", "image/png", "image/webp"]);
export const THUMB_BYTES = 32 * 1024;

/** The bytes of a preview, or nothing if it breaks a rule. */
export function thumbBytes(t?: Thumb): Uint8Array | undefined {
  if (!t || !TYPES.has(t.type) || typeof t.data !== "string") return;
  // Base64 is 4 characters per 3 bytes; refuse before decoding.
  if (t.data.length > Math.ceil(THUMB_BYTES / 3) * 4) return;
  try {
    const bytes = Uint8Array.from(atob(t.data), (c) => c.charCodeAt(0));
    return bytes.length && bytes.length <= THUMB_BYTES ? bytes : undefined;
  } catch {
    return;
  }
}

/** A short stand-in for a preview: the file's extension in capitals, or FILE.
    Shown when the sender gave no preview, or one that could not be drawn. */
export function badge(name: string): string {
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1) : "";
  return /^[A-Za-z0-9]{1,4}$/.test(ext) ? ext.toUpperCase() : "FILE";
}

/** The square beside a file: its preview, drawn onto a canvas so no image
    address is ever made, or the type placeholder. */
function Preview({ name, thumb }: { name: string; thumb?: Thumb }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [drawn, setDrawn] = useState(false);
  useEffect(() => {
    setDrawn(false);
    const bytes = thumbBytes(thumb);
    if (!bytes || typeof createImageBitmap !== "function") return;
    let live = true;
    createImageBitmap(new Blob([bytes as BlobPart], { type: thumb!.type })).then(
      (image) => {
        const c = canvas.current;
        const g = c?.getContext("2d");
        if (live && c && g && image.width && image.height) {
          // Fill the square, cropping the longer side.
          const s = Math.min(image.width, image.height);
          g.clearRect(0, 0, c.width, c.height);
          g.drawImage(
            image,
            (image.width - s) / 2,
            (image.height - s) / 2,
            s,
            s,
            0,
            0,
            c.width,
            c.height,
          );
          setDrawn(true);
        }
        image.close();
      },
      // Not a picture after all: the placeholder stays.
      () => {},
    );
    return () => {
      live = false;
    };
  }, [thumb?.type, thumb?.data]);
  return (
    <span className={drawn ? "thumb drawn" : "thumb"} aria-hidden="true">
      {!drawn && badge(name)}
      <canvas ref={canvas} width={80} height={80} hidden={!drawn} />
    </span>
  );
}

/** One incoming request, with no engine attached: what it says and two
    answers. Kept apart from the engine so it can be tested on its own. */
export function Request({
  t,
  from,
  accept,
  decline,
  reply,
  choose = false,
}: {
  t: Ask;
  /** Who is asking, as the person named them. */
  from: string;
  /** `only` is given when the person ticked fewer than all files: the
      indices to take, in order. It is left out when everything is taken. */
  accept(id: string, only?: number[]): void;
  decline(id: string): void;
  /** A Reply field for this request, shown when given: see reply.tsx. */
  reply?: ReactNode;
  /** Offer a checkbox per file. Leave off unless `accept` can honour a
      subset; otherwise unticked files would still arrive. */
  choose?: boolean;
}) {
  const list = t.files ?? [];
  // Choosing needs every file listed, so a bundle over SHOWN takes all.
  const pick = choose && list.length > 1 && list.length <= SHOWN;
  const [off, setOff] = useState<ReadonlySet<number>>(new Set());
  const taken = pick ? list.map((_, i) => i).filter((i) => !off.has(i)) : [];
  const toggle = (i: number) =>
    setOff((o) => {
      const n = new Set(o);
      if (!n.delete(i)) n.add(i);
      return n;
    });
  const none = pick && taken.length === 0;
  return (
    <section className="panel" aria-live="polite">
      <h2>{asking(from, t.files)}</h2>
      <p>
        {none
          ? "No files chosen. Tick at least one to accept."
          : pick && taken.length < list.length
            ? `${count(taken.length)} chosen, ${size(
                taken.reduce((n, i) => n + list[i].size, 0),
              )}`
            : size(t.total ?? 0)}
      </p>
      {t.message && <blockquote>{t.message}</blockquote>}
      {list.length > 1 && (
        <details>
          <summary>See files</summary>
          <ul>
            {list.slice(0, SHOWN).map((f, i) => (
              <li key={i}>
                <Preview name={f.name} thumb={f.thumb} />
                {pick ? (
                  <label>
                    <input
                      type="checkbox"
                      checked={!off.has(i)}
                      onChange={() => toggle(i)}
                    />
                    <span className="clip">{f.name}</span>
                  </label>
                ) : (
                  <span className="clip">{f.name}</span>
                )}
                <small>{size(f.size)}</small>
              </li>
            ))}
          </ul>
          {list.length > SHOWN && (
            <small>
              Showing {SHOWN} of {list.length}. Accepting takes all of them.
            </small>
          )}
        </details>
      )}
      <div className="pair">
        <button onClick={() => decline(t.id)}>Decline</button>
        <button
          className="primary"
          disabled={none}
          onClick={() =>
            pick && taken.length < list.length
              ? accept(t.id, taken)
              : accept(t.id)
          }
        >
          Accept
        </button>
      </div>
      {reply}
    </section>
  );
}
