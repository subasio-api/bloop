import { cmd } from "./api";
import type { Model } from "./model";
import { allowing, ReachDevice, ReachLive } from "./reach-view";

/** The sign, on the main window and above every dialog. */
export function ReachSign({ app }: { app: Model }) {
  const { snap, act, modal, deviceName, openReach } = app;
  return (
    <ReachLive
      reach={snap?.reach}
      name={deviceName}
      stop={() => act("reach-stop")}
      manage={modal ? undefined : openReach}
      answer={(id, key, yes) =>
        act("reach-answer", JSON.stringify({ id, key, yes }))
      }
      agent={(what) => act("reach-agent", JSON.stringify({ do: what }))}
    />
  );
}

export function ReachDialog({ app }: { app: Model }) {
  const { modal, snap, act, report, reachFor: id, deviceName } = app;
  if (modal !== "Reach" || !snap?.reach || !id) return null;
  return (
    <ReachDevice
      reach={snap.reach}
      id={id}
      name={deviceName(id)}
      allow={async (may, minutes) => {
        let folder: string | undefined;
        if (may === "run") {
          try {
            folder = (await cmd<string[]>("pick", "folders"))[0];
          } catch (e) {
            report(e);
          }
          if (!folder) return;
        }
        await act("reach-allow", allowing(id, may, minutes, folder));
      }}
      end={() => act("reach-end", id)}
      stopRun={(run) => act("reach-run-stop", run)}
      newRecord={() => act("reach-record")}
      agent={(what) => act("reach-agent", JSON.stringify({ do: what, id }))}
      copy={(text) => cmd("copy", text).catch(report)}
    />
  );
}
