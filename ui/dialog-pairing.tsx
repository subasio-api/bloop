import { Check, Ticket } from "lucide-react";
import { safety } from "./people-view";
import type { Model } from "./model";

export function PairingDialog({ app }: { app: Model }) {
  const {
    modal,
    snap,
    files,
    busy,
    joining,
    pairCode,
    setPairCode,
    phoneApp,
    deviceName,
    finishPairing,
    pairWith,
    openPhone,
    send,
    act,
    open,
  } = app;
  return (
    <>
      {modal === "Connect a phone" && !snap?.pairing?.peer && (
        <>
          <ol className="phone-steps">
            <li>
              On the phone, open {phoneApp?.text ?? "the Bloop web address"} and
              add it to the Home Screen.
            </li>
            <li>Open Bloop there and type the code shown below.</li>
          </ol>
          <div className="pair-panel phone-connect">
            {phoneApp?.configured && phoneApp.svg ? (
              <div
                className="qr"
                role="img"
                aria-label={"QR code for " + phoneApp.text}
                dangerouslySetInnerHTML={{ __html: phoneApp.svg }}
              />
            ) : (
              phoneApp && (
                <small className="caution">
                  This build has no phone web address set, so there is no QR
                  code. Pairing needs it; use Phone without internet below.
                </small>
              )
            )}
            {snap?.pairing?.code && !snap.pairing.error ? (
              <div role="status">
                <small>Type this on the phone</small>
                <output className="pair-code">{snap.pairing.code}</output>
                <small>
                  Works once, for 10 minutes, while this window is open. The
                  code is never part of the web address.
                </small>
                <small data-safety>
                  The phone then shows this computer's safety ID. It must read{" "}
                  <code>{safety(snap.id)}</code>.
                </small>
              </div>
            ) : (
              <>
                {snap?.pairing?.error && (
                  <small className="caution">{snap.pairing.error}</small>
                )}
                <button
                  className="wide"
                  disabled={!snap}
                  onClick={() => act("pair-show")}
                >
                  {snap?.pairing?.error ? "Make a new code" : "Show a code"}
                </button>
              </>
            )}
          </div>
          <details className="older">
            <summary>Phone without internet</summary>
            <p>
              Uses a local unencrypted link on the same Wi-Fi. Only for when the
              phone cannot reach the internet.
            </p>
            <button
              className="wide"
              disabled={!!busy}
              onClick={() => void openPhone()}
            >
              Set up a local link
            </button>
          </details>
        </>
      )}
      {(modal === "Connect a device" || modal === "Connect a phone") &&
        snap?.pairing?.peer && (
          <>
            <p>
              <Check /> Connected to{" "}
              <strong>{deviceName(snap.pairing.peer)}</strong>. You can now send
              to each other.
            </p>
            {modal === "Connect a phone" && (
              <p data-safety>
                On the phone, tap <b>They match</b> only if it shows{" "}
                <code>{safety(snap.id)}</code>.
              </p>
            )}
            <h3>Is it your own device?</h3>
            <p>Files from your own devices can arrive without asking.</p>
            <button className="wide" onClick={() => finishPairing(true)}>
              Yes, it’s mine
            </button>
            <button
              className="wide primary"
              onClick={() => finishPairing(false)}
            >
              No, ask me each time
            </button>
          </>
        )}
      {modal === "Connect a device" && !snap?.pairing?.peer && (
        <>
          <p>
            One computer shows a code, the other types it. Read it aloud or send
            it privately. It works on any network.
          </p>
          <div className="pair-panel">
            {snap?.pairing?.code && !snap.pairing.error ? (
              <div role="status">
                <small>Type this on the other computer</small>
                <output className="pair-code">{snap.pairing.code}</output>
                <small>
                  Works once, for 10 minutes, while this window is open.
                </small>
              </div>
            ) : (
              <>
                {snap?.pairing?.error && (
                  <small className="caution">{snap.pairing.error}</small>
                )}
                <button
                  className="wide"
                  disabled={!snap || joining}
                  onClick={() => act("pair-show")}
                >
                  {snap?.pairing?.error ? "Make a new code" : "Show a code"}
                </button>
              </>
            )}
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void pairWith();
              }}
            >
              <input
                className="wide"
                aria-label="Code from the other computer"
                placeholder="Or type the other computer’s code"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
                value={pairCode}
                onChange={(e) => setPairCode(e.target.value)}
              />
              <button
                className="wide primary"
                disabled={joining || !pairCode.trim()}
              >
                {joining ? "Looking for it…" : "Connect"}
              </button>
            </form>
          </div>
          <details className="older">
            <summary>Send once, without connecting</summary>
            <p>
              A ticket carries one transfer. Anyone who has it can take the
              files, so send it privately.
            </p>
            <div className="actions">
              <button disabled={!!busy} onClick={() => send()}>
                <Ticket />
                {files.length ? "Share a ticket" : "Choose files to share"}
              </button>
              <button onClick={() => open("Receive ticket")}>
                <Ticket />
                Use a ticket
              </button>
            </div>
          </details>
        </>
      )}
    </>
  );
}
