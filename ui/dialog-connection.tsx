import { cmd } from "./api";
import type { Model } from "./model";

export function ConnectionDialog({ app }: { app: Model }) {
  const {
    modal,
    snap,
    prefs,
    peers,
    nearby,
    nearbyIds,
    copied,
    copy,
    act,
    open,
    report,
    refreshNetwork,
  } = app;
  return (
    <>
      {modal === "Connection" && (
        <>
          <div className="network-status">
            <div>
              <strong>Internet help</strong>
              <small>
                {prefs?.offline
                  ? "Turned off"
                  : snap?.online
                    ? "Connected · used when devices can’t reach each other directly, always encrypted"
                    : snap?.relayStatus ||
                      "Not connected · internet transfers may be unavailable"}
              </small>
            </div>
            <div>
              <strong>Nearby discovery</strong>
              <small>
                {snap?.discovery
                  ? "Listening on local networks"
                  : "Unavailable · connect with a code"}
              </small>
            </div>
            <div>
              <strong>Devices</strong>
              <small>
                {
                  peers.filter(
                    (p) => snap?.presence?.[p.id]?.state === "Reachable",
                  ).length
                }{" "}
                reachable · {nearby.length} discovered locally
              </small>
            </div>
          </div>
          <label>
            Never use internet help
            <input
              type="checkbox"
              checked={!!prefs?.offline}
              onChange={() => act("offline")}
            />
          </label>
          <p>
            Keep this off for eduroam, campus Wi-Fi and different networks. Some
            networks block discovery or direct connections; adding a device with
            a code lets Bloop use encrypted internet help.
          </p>
          <div className="actions">
            <button onClick={refreshNetwork}>Check connections</button>
            <button
              onClick={() =>
                cmd(
                  "copy",
                  JSON.stringify(
                    {
                      version: snap?.version,
                      platform: navigator.platform,
                      mode: prefs?.offline ? "direct only" : "automatic",
                      relay: snap?.relayStatus,
                      discoveryListening: snap?.discovery,
                      devices: peers.map((p) => ({
                        nearby: nearbyIds.has(p.id),
                        status: snap?.presence?.[p.id]?.state,
                        route: snap?.presence?.[p.id]?.route,
                      })),
                    },
                    null,
                    2,
                  ),
                )
                  .then(() => copy(true))
                  .catch((e) => report(e))
              }
            >
              {copied ? "Diagnostics copied" : "Copy diagnostics"}
            </button>
            <button className="primary" onClick={() => open("Devices")}>
              Manage devices
            </button>
          </div>
          <small>
            Nearby discovery uses your local IP network, not Bluetooth. If no
            relay is available and the network blocks peer traffic, switch to a
            private hotspot or another network.
          </small>
        </>
      )}
    </>
  );
}
