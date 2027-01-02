import { Folder } from "lucide-react";
import { HoldAndRelay, relayAllowlist } from "./settings-panel";
import { FastLane } from "./fast-lane";
import { ModuleSwitches } from "./module-switches";
import { safety } from "./people-view";
import { cmd } from "./api";
import type { Model } from "./model";

export function SettingsDialog({ app }: { app: Model }) {
  const {
    modal,
    snap,
    prefs,
    theme,
    last,
    copiedText,
    setCopiedText,
    act,
    open,
    report,
  } = app;
  return (
    <>
      {modal === "Settings" && (
        <>
          <h3>Features</h3>
          <small>Each has its own page at the top of the window.</small>
          <ModuleSwitches
            offered={snap?.modules}
            chosen={prefs?.modules}
            set={(change) => act("module", change)}
          />
          {/* Only useful to someone with another computer of their own. */}
          {snap?.messages &&
            snap.people?.people.some((p) => p.tier === "own") && (
              <>
                <label>
                  Deliver messages for my other computers
                  <input
                    type="checkbox"
                    checked={snap.messages.holds}
                    onChange={(e) =>
                      act("message-hold", e.target.checked ? "on" : "off")
                    }
                  />
                </label>
                <small>
                  While one of them is off, this computer passes on what it
                  wrote. It can’t read those messages.
                </small>
              </>
            )}
          {snap?.messages && (
            <>
              <label>
                Let phones know when a message waits
                <input
                  type="checkbox"
                  checked={!!snap.messages.rings}
                  onChange={(e) =>
                    act("message-ring", e.target.checked ? "on" : "off")
                  }
                />
              </label>
              <small>
                For phones that asked for it. This computer then calls the
                phone’s notification service, run by Apple, Google, Microsoft or
                Mozilla. It learns this computer’s internet address and the
                time, never who writes or what.
              </small>
            </>
          )}
          <h3>Files</h3>
          <p>Save incoming files to</p>
          <button className="wide" onClick={() => act("folder")}>
            <Folder />
            <span className="clip">{snap?.folder}</span>
          </button>
          <label>
            Only saved devices can send to me
            <input
              type="checkbox"
              checked={!!prefs?.known_only}
              onChange={() => act("known-only")}
            />
          </label>
          <label>
            Keep transfer history
            <input
              type="checkbox"
              checked={!prefs?.no_history}
              onChange={() => act("keep-history")}
            />
          </label>
          <button className="wide" onClick={() => open("Devices")}>
            Manage devices
          </button>
          <HoldAndRelay
            holdAfter={prefs?.hold_after_secs}
            total={snap?.people?.hold_total}
            relays={snap?.relays}
            home={snap?.home}
            offline={!!prefs?.offline}
            chosen={prefs?.relay ?? ""}
            setRelay={(address) => act("relay", address)}
            setWait={(secs) => act("hold-after", String(secs))}
            setTotal={(action) => act("people", JSON.stringify(action))}
            access={relayAllowlist(
              // The whole key, which is the first part of the device code.
              snap && { id: snap.key.split("@")[0], name: snap.name },
              snap?.peers,
              snap?.people?.people.flatMap((p) => p.outdated_keys ?? []),
            )}
            accessCopied={copiedText === "relay-access"}
            copyAccess={(text) =>
              cmd("copy", text)
                .then(() => setCopiedText("relay-access"))
                .catch((e) => report(e))
            }
          />
          {snap?.reach && !prefs?.offline && (
            <FastLane
              on={!!snap.lane}
              save={(key) => cmd("lane", key).then(app.refresh)}
              open={(url) => cmd("open-link", url).catch((e) => report(e))}
            />
          )}
          <label>
            Connection
            <button onClick={() => open("Connection")}>
              {prefs?.offline ? "Without internet help" : "Automatic"}
            </button>
          </label>
          <h3>This computer</h3>
          <label>
            Appearance
            <select
              value={theme}
              onChange={(e) => act("theme", e.target.value)}
            >
              <option value="system">Same as computer</option>
              <option value="light">Light</option>
              <option value="dark">Dark</option>
            </select>
          </label>
          <label>
            Start in tray at login
            <input
              type="checkbox"
              checked={!!prefs?.login}
              onChange={() => act("login")}
            />
          </label>
          <label>
            “Send with Bloop” in the menu of files
            <input
              type="checkbox"
              checked={!prefs?.no_file_menu}
              onChange={() => act("file-menu")}
            />
          </label>
          <form
            className="line"
            onSubmit={(e) => {
              e.preventDefault();
              void act(
                "alias",
                String(new FormData(e.currentTarget).get("alias")),
              );
            }}
          >
            <input
              name="alias"
              aria-label="This computer’s nearby name"
              maxLength={40}
              defaultValue={prefs?.alias}
              placeholder={snap?.name}
            />
            <button>Set nearby name</button>
          </form>
          <small>Shown on this network after restarting Bloop.</small>
          <label>
            Clipboard shortcut ·{" "}
            {navigator.platform.includes("Mac") ? "⌘" : "Ctrl"} + Shift + B
            <input
              type="checkbox"
              checked={!!prefs?.beam}
              onChange={() => act("beam")}
            />
          </label>
          <small>
            On shortcut, send copied files, screenshots or text to{" "}
            {last
              ? prefs?.labels?.[last] || prefs?.saved[last]
              : "the last saved device you sent to"}
            . Images and text are saved locally first.
          </small>
          <h3>About</h3>
          <div className="line about">
            <span>Version</span>
            <code data-version>{snap?.version}</code>
          </div>
          <div className="line about">
            <span>This computer’s safety ID</span>
            <code>{snap && safety(snap.id)}</code>
          </div>
        </>
      )}
    </>
  );
}
