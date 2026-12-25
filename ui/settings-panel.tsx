// Away holding and relay, as Settings shows them: the one place for how long a
// request waits before it is held, how much may be held for everyone, and
// which relay this computer uses, and who may use it. No Tauri dependency, so
// tests can render it.
// The core checks every value again; this only offers the same choices.
import { useEffect, useState } from "react";
import { GIB } from "./people-rules";

/** The core's `MAX_RELAY_ADDRESS`. */
export const MAX_RELAY_ADDRESS = 255;

/** Why a typed personal relay address cannot be saved, or "" when it can.
 *  The same rules and words as the core's `personal_relay_choice`, so the
 *  person learns before saving; the core checks again, and alone knows the
 *  public relays (it refuses those with its own reason). Empty is allowed:
 *  it clears the choice. */
export function relayProblem(input: string): string {
  const s = input.trim();
  if (!s) return "";
  if (s.length > MAX_RELAY_ADDRESS) return "That relay address is too long";
  if (/[,\s]/.test(s)) return "Enter one relay address";
  if (!s.toLowerCase().startsWith("https://"))
    return "Enter an address starting with https://";
  try {
    if (!new URL(s).hostname) return "That is not a relay address";
  } catch {
    return "That is not a relay address";
  }
  return "";
}

/** What saving the field sends to the core: the trimmed address, or null
 *  when there is nothing to send (a problem, or no change from `chosen`). */
export function relayToSave(text: string, chosen: string): string | null {
  const next = text.trim();
  return relayProblem(next) || next === chosen ? null : next;
}

export const RELAY_CHOICE_HELP =
  "Bloop tries direct paths first, then this relay, and the public relays only if it cannot be reached. Saving reconnects, so wait until no files are moving. Each device that should use it needs the same address here and a place on its allowlist; no password is stored.";

type ChoiceProps = { chosen: string; save: (address: string) => unknown };

/** The one place to type the personal relay. `save` gets the trimmed address,
 *  or "" to clear it and use the relays this build lists. */
export function RelayChoice({ chosen, save }: ChoiceProps) {
  return (
    <div data-testid="relay-choice">
      <RelayField chosen={chosen} save={save} />
      {chosen && (
        <button type="button" onClick={() => save("")}>
          Clear
        </button>
      )}
    </div>
  );
}

function RelayField({ chosen, save }: ChoiceProps) {
  const [text, setText] = useState(chosen);
  // A saved (normalised) address, or one cleared elsewhere, shows as stored.
  useEffect(() => setText(chosen), [chosen]);
  const problem = relayProblem(text);
  const next = relayToSave(text, chosen);
  return (
    <>
    <form
      className="line"
      onSubmit={(e) => {
        e.preventDefault();
        if (next !== null) save(next);
      }}
    >
      <input
        type="url"
        name="relay"
        aria-label="Your relay address"
        aria-invalid={problem ? true : undefined}
        aria-describedby="relay-choice-help"
        inputMode="url"
        autoComplete="off"
        spellCheck={false}
        maxLength={MAX_RELAY_ADDRESS + 1}
        placeholder="https://relay.example.org"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <button type="submit" disabled={next === null}>
        Save relay
      </button>
    </form>
    <small id="relay-choice-help" role={problem ? "alert" : undefined}>
      {problem || RELAY_CHOICE_HELP}
    </small>
    </>
  );
}

/** Waits offered before a trusted friend's files are held, in seconds. The
 *  core's `HOLD_AFTER_CHOICES` lists the same ones. */
export const HOLD_WAITS = [30, 60, 120, 300, 600];
/** **[Default]** 60 s. */
export const DEFAULT_WAIT = 60;

/** The wait in effect: unset or anything not offered is the default, as in
 *  the core. */
export const holdWait = (secs: number | undefined) =>
  secs !== undefined && HOLD_WAITS.includes(secs) ? secs : DEFAULT_WAIT;

export function waitText(secs: number): string {
  const text =
    secs < 60 ? `${secs} seconds` : secs === 60 ? "1 minute" : `${secs / 60} minutes`;
  return secs === DEFAULT_WAIT ? `${text} (default)` : text;
}

/** Space offered for everyone together. **[Default]** 10 GB. */
export const DEFAULT_TOTAL = 10 * GIB;
export const TOTAL_CHOICES = [1, 2, 5, 10, 20, 50, 100].map((g) => g * GIB);

/** The offered totals, plus the current one if it was set some other way, so
 *  the list always shows what applies. */
export function totalChoices(current: number): number[] {
  return TOTAL_CHOICES.includes(current) || current <= 0
    ? TOTAL_CHOICES
    : [...TOTAL_CHOICES, current].sort((a, b) => a - b);
}

export const totalText = (bytes: number) => {
  const gb = bytes / GIB;
  const text = `${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
  return bytes === DEFAULT_TOTAL ? `${text} (default)` : text;
};

/** The single change the total selector sends to the core. */
export const holdTotal = (total: number) => ({ do: "hold-total", total });

/** Which relay this computer waits on, as the core reports it: "own",
 *  "fallback" (own relay not reached at start, or lost for 45 s while
 *  running), "public" or "none". Anything
 *  else, or nothing yet, is unknown. */
export type Home = "own" | "fallback" | "public" | "none";
export const homeOf = (h: unknown): Home | undefined =>
  h === "own" || h === "fallback" || h === "public" || h === "none" ? h : undefined;

/** The relay line: what this computer falls back to when a direct path is
 *  not possible: the relay chosen below, or the ones this build lists. */
export function relayText(
  relays: string[] | undefined,
  offline: boolean,
  home?: unknown,
): string {
  if (offline) return "None · Bloop works on this network only";
  const own = (relays ?? []).map(host).filter(Boolean);
  if (!own.length) return "Public relay (slower)";
  if (homeOf(home) === "fallback")
    return `Public relay (slower) · ${own.join(", ")} not reached`;
  return `Your relay · ${own.join(", ")}`;
}

export function relayDetail(
  relays: string[] | undefined,
  offline: boolean,
  home?: unknown,
): string {
  if (offline) return "Turn on internet help under Connection to reach devices elsewhere.";
  if (!(relays ?? []).length)
    return "Direct paths are tried first. No relay of your own is set, so far-away transfers can be slow; the same Wi-Fi or a phone hotspot is faster.";
  const sealed =
    "Relays forward encrypted data and cannot read files, names, previews or notes.";
  // Never promises more than the core did: a device that is not on your
  // relay's allowlist, or Bloop 0.4.2, can only reach this computer directly.
  if (homeOf(home) === "fallback")
    return `Bloop could not reach your relay, at start or for a while since, so this computer waits on the public one for now. Bloop asks your relay again in the background, less often the longer it stays away, and goes back to it when no files are moving. Check the relay is running and this computer is on its allowlist. ${sealed}`;
  return `Direct paths are tried first, then your relay. The public relay is used only if yours cannot be reached. Devices must be on your relay’s allowlist to reach this computer through it; Bloop 0.4.2 reaches it only directly. ${sealed}`;
}

/** An identity as a relay allowlist takes it: letters and digits only, so no
 *  saved value can break out of its quoted string in the config file. */
const IDENTITY = /^[0-9a-z]{32,64}$/i;

/** A device as the allowlist names it. */
export type Member = { id: string; name: string };

/** A name made safe for a one-line config comment. */
function comment(name: string | undefined): string {
  return (name ?? "")
    .replace(/[\p{Cc}\p{Zl}\p{Zp}]/gu, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 60);
}

/** The `[access]` section for the owner's `iroh-relay.toml`: this computer
 *  first, then every device saved here (phones included, since each has its
 *  own identity). Invalid or repeated identities are left out. Empty when
 *  there is nothing to list. Only text to copy: Bloop never sends it
 *  anywhere and the relay is changed by hand.
 *
 *  The relay never sees which Bloop release a device runs, so this list is
 *  where the minimum supported release reaches it: a saved device known to
 *  run an older release (`outdated`, keys from the core's people view) is
 *  left off and named in a comment, so it is listed again once it updates
 *  and the list is copied anew. Devices whose release is unknown stay. */
export function relayAllowlist(
  self: Member | undefined,
  peers: Member[] | undefined,
  outdated?: Iterable<string>,
): string {
  const old = new Set([...(outdated ?? [])].map((k) => k.trim().toLowerCase()));
  const seen = new Set<string>();
  const lines: string[] = [];
  const left: string[] = [];
  const add = (id: string | undefined, label: string, mine = false) => {
    const key = (id ?? "").trim();
    if (!IDENTITY.test(key) || seen.has(key.toLowerCase())) return;
    seen.add(key.toLowerCase());
    if (!mine && old.has(key.toLowerCase())) {
      left.push(`# Left out until it updates Bloop: ${label}`);
      return;
    }
    lines.push(`  "${key}", # ${label}`);
  };
  if (self) {
    const name = comment(self.name);
    add(self.id, name ? `This computer (${name})` : "This computer", true);
  }
  for (const p of peers ?? []) add(p.id, comment(p.name) || "Saved device");
  if (!lines.length) return "";
  return ["[access]", "allowlist = [", ...lines, "]", ...left].join("\n");
}

/** Who may use the owner's relay, as text to paste into its config. */
export function RelayAccess({
  list,
  copied,
  copy,
}: {
  list: string;
  copied?: boolean;
  copy?: (text: string) => unknown;
}) {
  if (!list) return null;
  return (
    <details data-testid="relay-access">
      <summary>Who may use your relay</summary>
      <small>
        Your relay refuses devices it does not know, so strangers cannot use
        it. Replace the [access] section of its iroh-relay.toml with these
        lines and restart it. Remove any device you do not want on it. After
        pairing a new device, copy the list again.
      </small>
      <pre>{list}</pre>
      {copy && (
        <button type="button" onClick={() => copy(list)}>
          {copied ? "Copied" : "Copy list"}
        </button>
      )}
    </details>
  );
}

/** The opt-in modules Settings lists. Neither is part of this version, so
 *  neither can be turned on: both stay off, nothing of theirs is loaded, and
 *  the panel says so rather than offering a switch that does nothing. */
export const MODULES = [
  {
    id: "message",
    name: "Bloop Message",
    about: "Encrypted messages with trusted friends.",
  },
  {
    id: "interact",
    name: "Bloop Interact",
    about: "Encrypted calls and screen sharing with trusted friends.",
  },
] as const;

/** A module's state as shown: off, and why it cannot be changed yet. */
export const moduleState = (_id: (typeof MODULES)[number]["id"]) =>
  "Off · not in this version";

export function Modules() {
  return (
    <section aria-label="Modules">
      <h3>Modules</h3>
      {MODULES.map((m) => (
        <label key={m.id}>
          <span>
            {m.name}
            <small> · {m.about}</small>
          </span>
          <input
            type="checkbox"
            checked={false}
            disabled
            readOnly
            aria-describedby={`module-${m.id}`}
          />
          <small id={`module-${m.id}`}>{moduleState(m.id)}</small>
        </label>
      ))}
      <small>
        Modules are off unless you turn them on, and add nothing while off.
      </small>
    </section>
  );
}

function host(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return "";
  }
}

export function HoldAndRelay({
  holdAfter,
  total,
  relays,
  home,
  offline,
  setWait,
  setTotal,
  access = "",
  accessCopied,
  copyAccess,
  chosen = "",
  setRelay,
}: {
  /** The personal relay saved in Settings ("" for none). */
  chosen?: string;
  /** Saves a personal relay address; without it no field is offered. */
  setRelay?: (address: string) => unknown;
  holdAfter: number | undefined;
  /** Unknown until the people view arrives; then the selector is hidden. */
  total: number | undefined;
  relays: string[] | undefined;
  /** The relay the core waits on; see `homeOf`. */
  home?: unknown;
  offline: boolean;
  setWait: (secs: number) => unknown;
  setTotal: (action: ReturnType<typeof holdTotal>) => unknown;
  /** `relayAllowlist` for this computer; shown only with a relay of its own. */
  access?: string;
  accessCopied?: boolean;
  copyAccess?: (text: string) => unknown;
}) {
  const wait = holdWait(holdAfter);
  const ownRelay = !offline && (relays ?? []).some(Boolean);
  return (
    <section aria-label="Away holding and relay">
      <h3>Away holding</h3>
      <label>
        Hold after
        <select value={wait} onChange={(e) => setWait(Number(e.target.value))}>
          {HOLD_WAITS.map((s) => (
            <option key={s} value={s}>
              {waitText(s)}
            </option>
          ))}
        </select>
      </label>
      {total !== undefined && (
        <label>
          Held storage for everyone
          <select
            value={total}
            onChange={(e) => setTotal(holdTotal(Number(e.target.value)))}
          >
            {totalChoices(total).map((t) => (
              <option key={t} value={t}>
                {totalText(t)}
              </option>
            ))}
          </select>
        </label>
      )}
      <small>
        Only people you allow can leave files. They wait encrypted until you
        review them. Each person’s limit is set under Manage devices.
      </small>
      <h3>Relay</h3>
      <p data-testid="relay">{relayText(relays, offline, home)}</p>
      <small>{relayDetail(relays, offline, home)}</small>
      {!offline && setRelay && <RelayChoice chosen={chosen} save={setRelay} />}
      {ownRelay && (
        <RelayAccess list={access} copied={accessCopied} copy={copyAccess} />
      )}
    </section>
  );
}
