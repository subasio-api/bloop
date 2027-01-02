// The way for two computers whose networks keep them apart. One of them needs the
// person's own key. It is typed here once and never shown again. No Tauri dependency,
// so tests can render it.
import { useState } from "react";

export const LANE_PAGE =
  "https://developers.cloudflare.com/realtime/turn/generate-credentials/";

/** Why this can't be a key, or "" when it may be one. The core and Cloudflare judge. */
export function keyProblem(id: string, secret: string): string {
  const [a, b] = [id.trim(), secret.trim()];
  if (!a || !b) return "";
  if (!/^[\w-]{16,64}$/.test(a)) return "The key ID doesn’t look right.";
  if (!/^[\w-]{32,512}$/.test(b)) return "The secret doesn’t look right.";
  return "";
}

export function FastLane({
  on,
  save,
  open,
}: {
  on: boolean;
  /** Tries the key out and keeps it, or takes it away with "". */
  save(key: string): Promise<unknown>;
  open(url: string): unknown;
}) {
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [bad, setBad] = useState("");
  const problem = keyProblem(id, secret) || bad;
  const act = (key: string) => {
    setBusy(true);
    setBad("");
    save(key)
      .then(() => {
        setId("");
        setSecret("");
      })
      .catch((e) => setBad(String((e as Error)?.message || e)))
      .finally(() => setBusy(false));
  };
  return (
    <section aria-label="Fast lane">
      <h3>Fast lane</h3>
      <small>
        Some networks keep your computers apart, such as a guest Wi-Fi or a
        university’s. Using one from the other, or sending files between them,
        is then slow. A fast lane takes that through a Cloudflare server near
        you instead. It stays encrypted, so Cloudflare sees only that your
        computers talk, when and how much. One of your computers needs a key.
      </small>
      <small>
        This is optional and has a limit: Cloudflare gives 1,000 GB a month away
        and charges for more. Each computer therefore stops at 400 GB within 31
        days, so with two computers Bloop stays free. Connecting directly has no
        limit, nor has a relay of your own, set above.
      </small>
      {on ? (
        <label>
          <span role="status">On. Used only when nothing better works.</span>
          <button disabled={busy} onClick={() => act("")}>
            Remove key
          </button>
        </label>
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (id.trim() && secret.trim() && !problem)
              act(`${id.trim()}:${secret.trim()}`);
          }}
        >
          <div className="line">
            <input
              aria-label="Key ID"
              placeholder="Key ID"
              autoComplete="off"
              spellCheck={false}
              value={id}
              onChange={(e) => (setId(e.target.value), setBad(""))}
            />
            <input
              type="password"
              aria-label="Secret"
              placeholder="Secret"
              autoComplete="off"
              value={secret}
              onChange={(e) => (setSecret(e.target.value), setBad(""))}
            />
            <button
              type="submit"
              disabled={busy || !id.trim() || !secret.trim() || !!problem}
            >
              {busy ? "Trying it…" : "Turn on"}
            </button>
          </div>
          <button
            type="button"
            className="plain"
            onClick={() => open(LANE_PAGE)}
          >
            How to get a key
          </button>
        </form>
      )}
      {problem && (
        <small className="bad" role="alert">
          {problem}
        </small>
      )}
    </section>
  );
}
