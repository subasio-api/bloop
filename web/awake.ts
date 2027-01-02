// A phone that locks itself stops web apps, so the screen stays on while
// something would end with it.
import { useEffect, useState } from "react";

/** Whether the screen is being kept awake: held, or only asked of the person. */
export type Screen = "off" | "on" | "manual";

/** Keeps the screen on while `busy`. */
export function useAwake(busy: boolean): Screen {
  const [screen, setScreen] = useState<Screen>("off");
  useEffect(() => {
    if (!busy) {
      setScreen("off");
      return;
    }
    setScreen("manual");
    if (!navigator.wakeLock) return;
    let lock: WakeLockSentinel | undefined;
    let asking = false;
    let ended = false;
    const hold = async () => {
      // The browser lets go of the lock when the page is hidden.
      if (document.hidden || lock || asking || ended) return;
      asking = true;
      try {
        const got = await navigator.wakeLock.request("screen");
        if (ended) return void got.release();
        lock = got;
        got.addEventListener("release", () => {
          if (lock === got) lock = undefined;
          if (!ended) setScreen("manual");
        });
        setScreen("on");
      } catch {
        // Low battery or a policy: the cue asks the person instead.
        if (!ended) setScreen("manual");
      } finally {
        asking = false;
      }
    };
    void hold();
    document.addEventListener("visibilitychange", hold);
    return () => {
      ended = true;
      document.removeEventListener("visibilitychange", hold);
      void lock?.release();
    };
  }, [busy]);
  return screen;
}
