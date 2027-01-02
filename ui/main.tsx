import changes from "./changes.json";
import { createRoot } from "react-dom/client";
import { Settings, Smartphone, WifiOff, X } from "lucide-react";
import { UpdateGate, UpdateReady } from "./update-gate";
import { IconButton, Modal } from "./controls";
import { useBloop } from "./model";
import { cmd } from "./api";
import { ReadyList } from "./ready-list";
import { SendPanel } from "./send-panel";
import { Feature, Places } from "./sections";
import { PeerList } from "./peer-list";
import { TransferList } from "./transfer-list";
import { HistoryList } from "./history-list";
import { ConnectionDialog } from "./dialog-connection";
import { SettingsDialog } from "./dialog-settings";
import { PairingDialog } from "./dialog-pairing";
import { DevicesDialog } from "./dialog-devices";
import { ShareDialogs } from "./dialog-share";
import { GroupDialog, NewGroupDialog } from "./group-view";
import { JumpDialog } from "./jump";
import { Chat } from "./chat";
import { ReachDialog, ReachSign } from "./dialog-reach";
import { CallScreen, CallSign, WindowDialog } from "./call";
import { talks } from "./call-view";
import { SoundDialog } from "./sound-settings";
import "./tokens.css";

function App() {
  const app = useBloop();
  const {
    snap,
    error,
    fail,
    busy,
    modal,
    open,
    light,
    native,
    report,
    refresh,
    updating,
    updateAct,
    openConnectPhone,
    close,
    release,
    announce,
    prefs,
    update,
    gated,
    running,
    place,
  } = app;
  const warning = error && (
    <aside role="alert">
      <div>{error}</div>
      <IconButton label="Dismiss" onClick={() => fail("")}>
        <X />
      </IconButton>
    </aside>
  );
  if (gated)
    return (
      <div className={light ? "app light" : "app"}>
        <UpdateGate
          update={update}
          transfers={running}
          sharing={!!snap?.sharing}
          talking={talks(snap?.call)}
          busy={updating}
          act={updateAct}
          error={error}
        >
          {/* They go on meanwhile, and only here can they be ended. */}
          <div className="dock">
            <ReachSign app={app} />
            <CallSign app={app} />
          </div>
        </UpdateGate>
      </div>
    );
  // Messages fill the window; everything else is a page that scrolls.
  const chatting = place === "message" && !!snap?.messages;
  return (
    <div
      className={["app", light ? "light" : "", chatting ? "chatting" : ""]
        .filter(Boolean)
        .join(" ")}
    >
      {release && (
        <div className="updated">
          <details>
            <summary>
              Updated to v{release} · {changes.length}{" "}
              {changes.length === 1 ? "change" : "changes"}
            </summary>
            <ul>
              {changes.map((change) => (
                <li key={change}>{change}</li>
              ))}
            </ul>
          </details>
          <button
            onClick={() => announce("")}
            aria-label={`Dismiss update to ${release}`}
          >
            Dismiss
          </button>
        </div>
      )}
      <header>
        <div className="bar">
          <span className="wordmark">bloop</span>
          <div className="identity">
            <strong>{snap?.name || "Bloop"}</strong>
            {!snap && (
              <small>{native ? "Starting…" : "Open in the desktop app"}</small>
            )}
          </div>
          <button
            className="plain"
            title="View network status and connection options"
            onClick={() => open("Connection")}
          >
            {prefs?.offline ? (
              <WifiOff />
            ) : (
              <i className={snap?.online ? "" : "status-pending"} />
            )}
            {prefs?.offline
              ? "Internet help off"
              : snap?.online
                ? "Ready"
                : snap
                  ? "Nearby only"
                  : "Starting"}
          </button>
          <span className="divider" />
          <button onClick={openConnectPhone} disabled={!snap || !!busy}>
            <Smartphone />
            {snap?.sharing ? "Sharing with phone" : "Connect a phone"}
          </button>
          <IconButton label="Settings" onClick={() => open("Settings")}>
            <Settings />
          </IconButton>
        </div>
        <Places app={app} />
      </header>
      <main>
        {!modal && <ReachSign app={app} />}
        {!modal && warning}
        <UpdateReady update={update} busy={updating} act={updateAct} />
        {!snap && native && error && (
          <button
            onClick={() =>
              cmd("init")
                .then(refresh)
                .then(() => fail(""))
                .catch((e) => report(e))
            }
          >
            Retry network startup
          </button>
        )}
        {snap?.warnings?.length ? (
          <aside role="status">
            {snap.warnings.map((w, i) => (
              <p key={i}>{w}</p>
            ))}
          </aside>
        ) : null}
        <CallScreen app={app} />
        {snap?.messages ? (
          <div className="asking">
            <ReadyList app={app} />
          </div>
        ) : (
          <ReadyList app={app} />
        )}
        {/* Hidden, not gone: what was typed there stays. */}
        <div hidden={place !== "send"}>
          <SendPanel app={app} />
          <PeerList app={app} />
        </div>
        {chatting ? (
          <Chat app={app} />
        ) : (
          place !== "send" && <Feature app={app} of={place} key={place} />
        )}
        {!chatting && <TransferList app={app} />}
        <div hidden={place !== "send"}>
          <HistoryList app={app} />
        </div>
      </main>
      {snap?.call && !modal && (
        <div className="dock">
          <CallSign app={app} />
        </div>
      )}
      {modal && (
        <Modal
          key={modal}
          title={
            (modal === "Reach" &&
              `Reach for ${app.deviceName(app.reachFor)}`) ||
            modal
          }
          close={close}
        >
          <ReachSign app={app} />
          <CallSign app={app} />
          {warning}
          <ShareDialogs app={app} />
          <ConnectionDialog app={app} />
          <SettingsDialog app={app} />
          <PairingDialog app={app} />
          <DevicesDialog app={app} />
          <JumpDialog app={app} />
          <NewGroupDialog app={app} />
          <GroupDialog app={app} />
          <ReachDialog app={app} />
          <WindowDialog app={app} />
          <SoundDialog app={app} />
        </Modal>
      )}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
