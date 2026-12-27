import { useState } from "react";
import {
  MessageCircle,
  Monitor,
  Phone,
  Plus,
  Radio,
  Smartphone,
  Star,
} from "lucide-react";
import { personToMessage } from "./message-rules";
import { safety } from "./people-view";
import { reachable } from "./reach-view";
import { callable } from "./call-view";
import type { Model } from "./model";

export function PeerList({ app }: { app: Model }) {
  const {
    snap,
    prefs,
    peers,
    orderedPeers,
    pinned,
    phoneIds,
    drag,
    busy,
    send,
    open,
    presenceLabel,
    deviceName,
    openMessages,
    openReach,
    act,
  } = app;
  const [query, search] = useState(""),
    [group, filter] = useState("");
  const groups = [
    ...new Map(
      Object.values(prefs?.groups ?? {})
        .flat()
        .map((g) => [g.toLowerCase(), g]),
    ).values(),
  ].sort((a, b) => a.localeCompare(b));
  const visible = orderedPeers.filter((p) => {
    const tags = prefs?.groups?.[p.id] ?? [];
    return (
      (!group || tags.some((g) => g.toLowerCase() === group)) &&
      [p.name, prefs?.labels?.[p.id], p.id, ...tags]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase())
    );
  });
  return (
    <>
      <section>
        <div className="line heading">
          <div className="actions">
            <h2>Send to</h2>
            {peers.length > 0 && (
              <button onClick={() => open("Connect a device")}>
                <Plus /> Connect a device
              </button>
            )}
            {peers.length > 0 && (
              <button className="plain" onClick={() => open("Devices")}>
                Manage
              </button>
            )}
          </div>
        </div>
        {(peers.length > 3 || query || group) && (
          <div className="filters">
            <input
              type="search"
              placeholder="Find a device or group"
              aria-label="Find a device or group"
              value={query}
              onChange={(e) => search(e.target.value)}
            />
            <label className="group-filter">
              Group
              <select
                aria-label="Filter by group"
                value={group}
                onChange={(e) => filter(e.target.value)}
              >
                <option value="">All groups</option>
                {groups.map((g) => (
                  <option key={g} value={g.toLowerCase()}>
                    {g}
                  </option>
                ))}
              </select>
            </label>
          </div>
        )}
        {peers.length && !visible.length ? (
          <button
            onClick={() => {
              search("");
              filter("");
            }}
          >
            No matches · Clear filters
          </button>
        ) : null}
        {peers.length ? (
          <div className="peers">
            {visible.map((p) => {
              const device = (
                <button
                  key={p.id}
                  className={`peer ${drag === p.id ? "over" : ""} ${prefs?.colors?.[p.id] ? `tone-${prefs.colors[p.id]}` : ""}`}
                  data-peer={p.id}
                  disabled={!!busy}
                  onClick={() => send(p.id)}
                >
                  {phoneIds.has(p.id) ? (
                    <Smartphone aria-label="Phone" />
                  ) : pinned.has(p.id) ? (
                    <Star />
                  ) : (
                    <Monitor />
                  )}
                  <span className="peer-info">
                    <strong>{prefs?.labels?.[p.id] || p.name}</strong>
                    {!!prefs?.groups?.[p.id]?.length && (
                      <small>{prefs.groups[p.id].join(" · ")}</small>
                    )}
                    {!prefs?.saved[p.id] && (
                      <small>
                        Not saved · <code>{safety(p.id)}</code>
                      </small>
                    )}
                    <small
                      className={
                        snap?.presence?.[p.id]?.state === "Reachable"
                          ? "reachable"
                          : ""
                      }
                    >
                      {presenceLabel(p.id)}
                    </small>
                  </span>
                </button>
              );
              // A person's own phone, while Reach is on.
              const reach =
                !!snap?.reach && reachable(snap.people?.people, phoneIds, p.id);
              const person =
                snap?.messages && personToMessage(snap.people?.people, p.id);
              const calls =
                !!snap?.call && callable(snap.people?.people, phoneIds, p.id);
              // Without any of these the device alone.
              if (!reach && !person && !calls) return device;
              const unread = person
                ? (snap?.messages?.unread[person.id] ?? 0)
                : 0;
              return (
                <div className="peer-line" key={p.id}>
                  {device}
                  <div className="peer-does">
                    {person && (
                      <button
                        aria-label={
                          `Messages with ${person.name}` +
                          (unread ? `, ${unread} new` : "")
                        }
                        onClick={() => openMessages(person.id)}
                      >
                        <MessageCircle />
                        Message
                        {unread > 0 && <span className="count">{unread}</span>}
                      </button>
                    )}
                    {calls && (
                      <button
                        aria-label={`Call ${deviceName(p.id)}`}
                        disabled={
                          !!snap?.call?.now && snap.call.now.state !== "ended"
                        }
                        onClick={() => act("call", p.id)}
                      >
                        <Phone />
                        Call
                      </button>
                    )}
                    {reach && (
                      <button
                        aria-label={`Reach for ${deviceName(p.id)}`}
                        onClick={() => openReach(p.id)}
                      >
                        <Monitor />
                        Reach
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="empty">
            <Radio />
            <div>
              <strong>No devices discovered yet</strong>
              <small>
                Same Wi-Fi? Open Bloop on both computers. Different Wi-Fi or
                campus network? Connect with a short code.
              </small>
              <button
                className="device-empty-action"
                onClick={() => open("Connect a device")}
              >
                Connect a device
              </button>
            </div>
          </div>
        )}
      </section>
    </>
  );
}
