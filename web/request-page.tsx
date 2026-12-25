import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { Request, type Ask } from "./request";
import "./app.css";

// Sample data only. Answers are written into the page, where the browser
// checks read them. Nothing here can start, accept or send anything.
const many: Ask = {
  id: "many",
  total: 250 * 1_000_000,
  message: "Slides for Monday",
  files: Array.from({ length: 250 }, (_, i) => ({
    name: `slide-${i + 1}.png`,
    size: 1_000_000,
  })),
};
const one: Ask = {
  id: "one",
  total: 2_000_000,
  files: [{ name: "photo.jpg", size: 2_000_000 }],
};

const trio: Ask = {
  id: "trio",
  total: 6_000_000,
  files: ["red.txt", "green.txt", "blue.txt"].map((name) => ({
    name,
    size: 2_000_000,
  })),
};

// Long names, one of them with no break points, for the narrow-screen check.
const long: Ask = {
  id: "long",
  total: 3_000_000,
  message: "Please read ".concat("this-note-has-one-very-long-unbroken-word-".repeat(3)),
  files: [
    { name: "an-extremely-long-holiday-photo-name-with-no-spaces-final-v2.jpeg", size: 1_000_000 },
    { name: "x".repeat(90) + ".pdf", size: 2_000_000 },
  ],
};

/** A small solid red PNG, made here so the check knows what it should show. */
async function redSquare(): Promise<string> {
  const c = new OffscreenCanvas(16, 16);
  const g = c.getContext("2d")!;
  g.fillStyle = "#d00000";
  g.fillRect(0, 0, 16, 16);
  const bytes = new Uint8Array(await (await c.convertToBlob({ type: "image/png" })).arrayBuffer());
  return btoa(String.fromCharCode(...bytes));
}

/** Previews as the engine hands them over: one good, and three the page
    must refuse to draw (not an image, a forbidden type, too large). */
const pictures = (red: string): Ask => ({
  id: "pics",
  total: 4_000_000,
  files: [
    { name: "beach.png", size: 1_000_000, thumb: { type: "image/png", data: red } },
    { name: "broken.png", size: 1_000_000, thumb: { type: "image/png", data: btoa("not a picture") } },
    { name: "drawing.svg", size: 1_000_000, thumb: { type: "image/svg+xml", data: red } },
    { name: "huge.jpg", size: 1_000_000, thumb: { type: "image/jpeg", data: "A".repeat(50_000) } },
  ],
});

function Page() {
  const [answers, setAnswers] = useState<string[]>([]);
  const [pics, setPics] = useState<Ask>();
  useEffect(() => {
    redSquare().then((red) => setPics(pictures(red)));
  }, []);
  // Accept writes the indices it was given, or "all" when none were.
  const answer = (what: string) => (id: string, only?: number[]) =>
    setAnswers((a) => [
      ...a,
      `${what}:${id}` + (what === "accept" ? `:${only?.join(",") ?? "all"}` : ""),
    ]);
  return (
    <main>
      <h1>Requests</h1>
      {[many, one, trio, long, ...(pics ? [pics] : [])].map((t) => (
        <Request
          key={t.id}
          t={t}
          from={
            t.id === "long"
              ? "Alexandra's very long named MacBook Pro in the study upstairs"
              : "Alex's Mac"
          }
          choose={t.id === "trio" || t.id === "long"}
          accept={answer("accept")}
          decline={answer("decline")}
        />
      ))}
      <ol aria-label="Answers" data-testid="answers">
        {answers.map((a, i) => (
          <li key={i}>{a}</li>
        ))}
      </ol>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Page />);
