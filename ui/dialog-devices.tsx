import { Copy, Plus, Smartphone, Star } from "lucide-react";
import { People, safety } from "./people-view";
import type { Model } from "./model";

export function DevicesDialog({ app }: { app: Model }) {
  const {
    modal,
    snap,
    prefs,
    peers,
    orderedPeers,
    pinned,
    phoneIds,
    copied,
    copyingCode,
    copyDeviceCode,
    deviceKey,
    setDeviceKey,
    deviceReview,
    setDeviceReview,
    saveReviewedDevice,
    reviewDevice,
    presenceLabel,
    refreshNetwork,
    act,
    open,
  } = app;
  return (
    <>
      {modal === "Devices" && (
        <>
          <button
            className="wide primary"
            onClick={() => open("Connect a device")}
          >
            <Plus /> Connect a device
          </button>
          {snap?.people && (
            <People
              view={snap.people}
              presence={snap.presence}
              messages={!!snap.messages}
              calls={!!snap.call}
              change={(action) => act("people", JSON.stringify(action))}
            />
          )}
          <div className="line">
            <h3>Nearby and saved devices</h3>
            <button onClick={refreshNetwork}>Check connections</button>
          </div>
          {!peers.length && (
            <small>
              No devices yet. Connect one above, or allow local network access
              on both computers.
            </small>
          )}
          {orderedPeers.map((p) => (
            <div className="contact" key={p.id}>
              <div className="line">
                <div className="grow">
                  <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                  <small>
                    <code>{safety(p.id)}</code> · {presenceLabel(p.id)}
                  </small>
                </div>
                {!prefs?.saved[p.id] && (
                  <button onClick={() => act("save", p.id)}>Save</button>
                )}
              </div>
              {(prefs?.saved[p.id] || prefs?.trusted.includes(p.id)) && (
                <label>
                  Accept files automatically
                  <input
                    type="checkbox"
                    checked={!!prefs?.trusted.includes(p.id)}
                    onChange={() => act("trust", p.id)}
                  />
                </label>
              )}
              <details>
                <summary>More</summary>
                <form
                  key={JSON.stringify([
                    prefs?.labels?.[p.id],
                    prefs?.groups?.[p.id],
                  ])}
                  onSubmit={(e) => {
                    e.preventDefault();
                    const data = new FormData(e.currentTarget);
                    void act(
                      "label",
                      JSON.stringify({
                        id: p.id,
                        label: data.get("label"),
                        groups: data.get("groups"),
                      }),
                    );
                  }}
                >
                  <input
                    name="label"
                    aria-label={`Name for ${p.name}`}
                    placeholder="Your name for it"
                    maxLength={48}
                    defaultValue={prefs?.labels?.[p.id]}
                  />
                  <input
                    name="groups"
                    aria-label={`Groups for ${p.name}`}
                    placeholder="Groups, such as Studio, Home"
                    defaultValue={prefs?.groups?.[p.id]?.join(", ")}
                  />
                  <button>Apply</button>
                </form>
                <div className="device-tools">
                  <button
                    onClick={() => act("pin", JSON.stringify({ id: p.id }))}
                  >
                    <Star fill={pinned.has(p.id) ? "currentColor" : "none"} />
                    {pinned.has(p.id) ? "Unpin" : "Pin"}
                  </button>
                  <button
                    onClick={() =>
                      act(
                        "phone-mark",
                        JSON.stringify({
                          id: p.id,
                          phone: !phoneIds.has(p.id),
                        }),
                      )
                    }
                  >
                    <Smartphone />
                    {phoneIds.has(p.id) ? "Not a phone" : "It’s a phone"}
                  </button>
                  <select
                    aria-label={`Color for ${p.name}`}
                    value={prefs?.colors?.[p.id] || "blue"}
                    onChange={(e) =>
                      act(
                        "color",
                        JSON.stringify({ id: p.id, color: e.target.value }),
                      )
                    }
                  >
                    <option value="blue">Blue</option>
                    <option value="violet">Violet</option>
                    <option value="green">Green</option>
                    <option value="orange">Orange</option>
                  </select>
                  {prefs?.saved[p.id] && (
                    <button onClick={() => act("forget", p.id)}>Forget</button>
                  )}
                  <button onClick={() => act("block", p.id)}>Block</button>
                </div>
              </details>
            </div>
          ))}
          {(prefs?.trusted ?? [])
            .filter((id) => !peers.some((p) => p.id === id))
            .map((id) => (
              <label key={id}>
                <span>
                  Accepts automatically from <code>{safety(id)}</code>
                </span>
                <input
                  type="checkbox"
                  checked
                  onChange={() => act("trust", id)}
                />
              </label>
            ))}
          <details className="older">
            <summary>Connect to an older version of Bloop</summary>
            <small>
              Exchange device codes, then compare safety IDs. This computer:{" "}
              <code>{snap?.id}</code>
            </small>
            <div className="pair-panel">
              <button
                className="wide"
                disabled={!snap || copyingCode}
                onClick={copyDeviceCode}
              >
                <Copy />{" "}
                {copyingCode
                  ? "Getting current device code…"
                  : copied
                    ? "Device code copied"
                    : "Copy my device code"}
              </button>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void (deviceReview ? saveReviewedDevice() : reviewDevice());
                }}
              >
                <input
                  className="wide"
                  aria-label="Other computer’s device code"
                  placeholder="Paste the other computer’s device code"
                  value={deviceKey}
                  onChange={(e) => {
                    setDeviceKey(e.target.value);
                    setDeviceReview(undefined);
                  }}
                />
                {deviceReview && (
                  <div className="verify-device">
                    <strong>Compare on the other computer</strong>
                    <code>{deviceReview.safety}</code>
                    <small>Only save if all four groups match.</small>
                  </div>
                )}
                <button className="wide primary" disabled={!deviceKey.trim()}>
                  {deviceReview
                    ? "Safety ID matches · save"
                    : "Review device code"}
                </button>
              </form>
            </div>
          </details>
          {Object.keys(prefs?.blocked ?? {}).length > 0 && <h3>Blocked</h3>}
          {Object.entries(prefs?.blocked ?? {}).map(([id, name]) => (
            <div className="line" key={id}>
              <small>
                {name} · <code>{safety(id)}</code>
              </small>
              <button onClick={() => act("block", id)}>Unblock</button>
            </div>
          ))}
        </>
      )}
    </>
  );
}
