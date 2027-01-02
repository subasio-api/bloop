import { useState } from "react";
import { HeldCard, RequestCard } from "./request-cards";
import { expiryText, heldExpiresAt } from "./people-rules";
import { clock, day } from "./format";
import type { Op } from "./ops";
import type { Model } from "./model";

export function ReadyList({ app }: { app: Model }) {
  const { snap, jobs, prefs, deviceName, act } = app;
  /** Reply drafts on request and held cards, and the card whose reply is on its way. */
  const [cardDrafts, setCardDrafts] = useState<Record<string, string>>({}),
    [cardReplying, setCardReplying] = useState<string | null>(null);
  /** Files unticked in each open request, by position. All start ticked. */
  const [unticked, setUnticked] = useState<Record<string, number[]>>({});
  /** Send a reply from a request or held card, keyed by the card. */
  async function replyFrom(key: string, op: Op, value: string) {
    setCardReplying(key);
    if (await act(op, value)) setCardDrafts((d) => ({ ...d, [key]: "" }));
    setCardReplying(null);
  }
  /** The inline Reply field of a request or held card. */
  const cardReply = (key: string) => ({
    draft: cardDrafts[key] ?? "",
    edit: (text: string) => setCardDrafts((d) => ({ ...d, [key]: text })),
    sending: cardReplying === key,
    act: (op: Op, value: string) => replyFrom(key, op, value),
  });
  const above = (transfer?: string) =>
    !transfer || !app.askedHere.split(",").includes(transfer);
  const held = (snap?.held ?? []).filter((h) => above(h.transfer));
  return (
    <>
      {jobs
        .filter((j) => j.state === "Request" && above(j.transfer))
        .map((j) => {
          const off = unticked[j.id] ?? [];
          const toggle = (k: number) =>
            setUnticked((all) => {
              const now = all[j.id] ?? [];
              return {
                ...all,
                [j.id]: now.includes(k)
                  ? now.filter((x) => x !== k)
                  : [...now, k],
              };
            });
          return (
            <RequestCard
              key={j.id}
              job={j}
              who={deviceName(j.peer)}
              canBlock={!prefs?.saved[j.peer]}
              off={off}
              toggle={toggle}
              act={act}
              reply={cardReply("req-" + j.id)}
            />
          );
        })}
      {held.length ? (
        <section className="ready" aria-label="Ready to accept">
          <h2>Ready to accept · {held.length}</h2>
          {held.map((h) => {
            const key = "held-" + h.id;
            const off = unticked[key] ?? [];
            const toggle = (entry: number) =>
              setUnticked((all) => {
                const now = all[key] ?? [];
                return {
                  ...all,
                  [key]: now.includes(entry)
                    ? now.filter((x) => x !== entry)
                    : [...now, entry],
                };
              });
            return (
              <HeldCard
                key={key}
                held={h}
                who={deviceName(h.peer)}
                when={`${day(h.heldAt)}, ${clock(h.heldAt)}`}
                expires={expiryText(
                  heldExpiresAt(
                    h.heldAt,
                    h.expiryHint,
                    snap?.people?.people.find((p) =>
                      p.devices.some((d) => d.key === h.peer),
                    )?.hold_expiry_ms,
                  ),
                  Date.now(),
                )}
                off={off}
                toggle={toggle}
                act={act}
                reply={cardReply(key)}
              />
            );
          })}
        </section>
      ) : null}
    </>
  );
}
