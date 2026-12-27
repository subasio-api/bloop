// A small picture of the first image among some files, to go with a message.
// Drawn anew, so nothing else the original says goes along, such as where it
// was taken. No picture is never a reason to fail.
import { THUMB_BYTES } from "./request";

const LARGEST = 40_000_000;
const jpeg = (c: HTMLCanvasElement) =>
  new Promise<Blob | null>((ok) => c.toBlob(ok, "image/jpeg", 0.75));

export async function smallPicture(
  files: File[],
): Promise<Uint8Array | undefined> {
  const file = files.find(
    (f) =>
      /^image\/(jpeg|png|webp|hei[cf])$/.test(f.type) && f.size <= LARGEST,
  );
  if (!file || typeof createImageBitmap !== "function") return;
  try {
    const image = await createImageBitmap(file);
    try {
      for (const side of [360, 240, 120]) {
        const by = Math.min(1, side / Math.max(image.width, image.height));
        const c = document.createElement("canvas");
        c.width = Math.max(1, Math.round(image.width * by));
        c.height = Math.max(1, Math.round(image.height * by));
        const g = c.getContext("2d")!;
        // JPEG has no transparency, and black would hide a dark drawing.
        g.fillStyle = "#fff";
        g.fillRect(0, 0, c.width, c.height);
        g.drawImage(image, 0, 0, c.width, c.height);
        const small = await jpeg(c);
        if (small?.type === "image/jpeg" && small.size <= THUMB_BYTES)
          return new Uint8Array(await small.arrayBuffer());
      }
    } finally {
      image.close();
    }
  } catch {
    // Not a picture after all.
  }
}
