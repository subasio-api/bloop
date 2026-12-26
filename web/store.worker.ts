// Writes received files to the page's private storage. Safari only allows
// fast writes from a worker.
import { RECEIVED_FOLDER } from "./keys";

export type StoreRequest =
  | { do: "open" | "close" | "forget"; key: string }
  | { do: "write"; key: string; bytes: Uint8Array<ArrayBuffer> }
  | { do: "clear" };
type Handle = {
  write(bytes: Uint8Array<ArrayBuffer>, options: { at: number }): number;
  truncate(size: number): void;
  flush(): void;
  close(): void;
};
const open = new Map<string, { handle: Handle; size: number }>();
const folder = async () =>
  (await navigator.storage.getDirectory()).getDirectoryHandle(RECEIVED_FOLDER, {
    create: true,
  });

async function run(r: StoreRequest): Promise<File | void> {
  if (r.do === "clear") {
    // Left from an earlier visit, and no longer offered for saving.
    const root = await navigator.storage.getDirectory();
    await root.removeEntry(RECEIVED_FOLDER, { recursive: true });
    return;
  }
  const dir = await folder();
  if (r.do === "open") {
    // A file started over after a failed attempt is still open from then, and
    // an open file cannot be opened again: let go of the old one first.
    open.get(r.key)?.handle.close();
    open.delete(r.key);
    const entry = await dir.getFileHandle(r.key, { create: true });
    const handle: Handle = await (
      entry as unknown as { createSyncAccessHandle(): Promise<Handle> }
    ).createSyncAccessHandle();
    handle.truncate(0);
    open.set(r.key, { handle, size: 0 });
  } else if (r.do === "write") {
    const f = open.get(r.key)!;
    if (f.handle.write(r.bytes, { at: f.size }) !== r.bytes.length)
      throw new Error("Storage is full");
    f.size += r.bytes.length;
  } else if (r.do === "close") {
    const f = open.get(r.key)!;
    f.handle.flush();
    f.handle.close();
    open.delete(r.key);
    return (await dir.getFileHandle(r.key)).getFile();
  } else {
    const names: string[] = [];
    for await (const name of (
      dir as unknown as { keys(): AsyncIterable<string> }
    ).keys())
      if (name.startsWith(`${r.key}-`)) names.push(name);
    for (const name of names) {
      open.get(name)?.handle.close();
      open.delete(name);
      await dir.removeEntry(name);
    }
  }
}
// One at a time, in the order asked.
let last: Promise<unknown> = Promise.resolve();
onmessage = ({ data }: MessageEvent<StoreRequest & { call: number }>) => {
  last = last
    .then(() => run(data))
    .then(
      (file) => postMessage({ call: data.call, file }),
      (e) => postMessage({ call: data.call, error: String(e) }),
    );
};
