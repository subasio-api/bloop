// Keeping the window current: the poll, the pushed job updates, files dropped
// on the window, and paste.
import { useEffect, type RefObject } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { cmd } from "./api";
import { applyTick, type Tick } from "./live";
import type { Job, Snapshot } from "./types";

export function useBloopEvents({
  native,
  shown,
  set,
  refresh,
  report,
  fail,
  add,
  over,
  send,
}: {
  native: boolean;
  shown: RefObject<Snapshot | undefined>;
  set: (s: Snapshot) => void;
  refresh: () => Promise<Snapshot>;
  report: (e: unknown) => void;
  fail: (message: string) => void;
  add: (paths: string[]) => void;
  over: (peer: string) => void;
  send: (peer: string, paths: string[]) => Promise<void>;
}) {
  useEffect(() => {
    if (!native) return;
    let timer: number,
      done = false,
      asking = false,
      again = false,
      initialized = false;
    // One answer at a time. Showing the window while one is on its way asks
    // once more afterwards instead of starting a second loop.
    const poll = async () => {
      if (asking) {
        again = true;
        return;
      }
      asking = true;
      again = false;
      let delay = 1600;
      try {
        if (!initialized) {
          await cmd("init");
          initialized = true;
          fail("");
        }
        if (!document.hidden) {
          const s = await refresh();
          if (s.preparing || s.pairing?.code) delay = 350;
          // Transfers push their own progress. This slower look is for what
          // a tick does not carry, and in case one is missed.
          else if (
            s.jobs.some((j) =>
              [
                "Transferring",
                "Holding",
                "Request",
                "Paused",
                "Awaiting acceptance",
                "Connecting",
              ].includes(j.state),
            )
          )
            delay = 1000;
        }
      } catch (e) {
        initialized = false;
        report(e);
      }
      asking = false;
      if (!done && (!document.hidden || !initialized))
        timer = window.setTimeout(poll, again ? 0 : delay);
    };
    const visibility = () => {
      clearTimeout(timer);
      if (!document.hidden) void poll();
    };
    document.addEventListener("visibilitychange", visibility);
    void poll();
    const ticks = listen<Tick<Job>>("jobs", ({ payload }) => {
      const now = shown.current;
      if (!now) return;
      const { next, refresh: stale } = applyTick<Job, Snapshot>(now, payload);
      shown.current = next;
      set(next);
      if (stale) {
        clearTimeout(timer);
        void poll();
      }
    });
    // A window that cannot listen still has the poll.
    ticks.catch(() => {});
    const listener = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "leave") {
        over("");
        return;
      }
      const peer = document
        .elementFromPoint(
          p.position.x / devicePixelRatio,
          p.position.y / devicePixelRatio,
        )
        ?.closest<HTMLElement>("[data-peer]")?.dataset.peer;
      if (p.type === "drop") {
        over("");
        if (peer) void send(peer, p.paths);
        else add(p.paths);
      } else over(peer || "window");
    });
    function paste(e: KeyboardEvent) {
      if (
        (e.ctrlKey || e.metaKey) &&
        e.key.toLowerCase() === "v" &&
        !(
          e.target instanceof HTMLInputElement ||
          e.target instanceof HTMLTextAreaElement
        ) &&
        !document.querySelector("dialog[open]")
      ) {
        e.preventDefault();
        cmd<string[]>("paste")
          .then(add)
          .catch((e) => report(e));
      }
    }
    window.addEventListener("keydown", paste);
    return () => {
      done = true;
      document.removeEventListener("visibilitychange", visibility);
      clearTimeout(timer);
      void listener.then((stop) => stop());
      void ticks.then((stop) => stop()).catch(() => {});
      window.removeEventListener("keydown", paste);
    };
  }, []);
}
