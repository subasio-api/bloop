import {
  ArrowUpFromLine,
  Clipboard,
  File,
  Folder,
  Plus,
  X,
} from "lucide-react";
import { size } from "./people-view";
import { IconButton } from "./controls";
import { basename } from "./format";
import type { Model } from "./model";

export function SendPanel({ app }: { app: Model }) {
  const { drag, files, stage, sizes, message, setMessage, pick, open } = app;
  return (
    <>
      <section className={"drop " + (drag ? "over" : "")}>
        {files.length ? (
          <>
            <div className="line">
              <h2>Ready to send · {files.length}</h2>
              <button
                className="plain"
                onClick={() => {
                  stage([]);
                  setMessage("");
                }}
              >
                Clear
              </button>
            </div>
            <div className="list">
              {files.map((f) => (
                <div className="row" key={f}>
                  {sizes[f] === null ? <Folder /> : <File />}
                  <span className="grow clip" title={f}>
                    {basename(f)}
                  </span>
                  {typeof sizes[f] === "number" && (
                    <code>{size(sizes[f])}</code>
                  )}
                  <IconButton
                    label={"Remove " + basename(f)}
                    onClick={() => stage((old) => old.filter((x) => x !== f))}
                  >
                    <X />
                  </IconButton>
                </div>
              ))}
            </div>
            <input
              className="wide"
              aria-label="Message to send with the files"
              placeholder="Add a message (optional)"
              maxLength={1000}
              value={message}
              onChange={(e) => setMessage(e.target.value)}
            />
          </>
        ) : (
          <>
            <ArrowUpFromLine className="upload" />
            <h1>
              {drag
                ? "Release to stage files"
                : "Drop files, folders, or paste to send"}
            </h1>
            <p>
              Paste screenshots, text, or files with{" "}
              <kbd>{navigator.platform.includes("Mac") ? "⌘" : "Ctrl"}</kbd>{" "}
              <kbd>V</kbd>
            </p>
          </>
        )}
        <div className="actions">
          <button className="primary" onClick={() => pick("files")}>
            <Plus />
            Add files
          </button>
          <button onClick={() => pick("folders")}>
            <Folder />
            Add folder
          </button>
          <button onClick={() => open("Send text")}>
            <Clipboard />
            Write text
          </button>
        </div>
      </section>
    </>
  );
}
