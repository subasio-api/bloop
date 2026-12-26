// The phone's personal relay preference: the same rule as the desktop's
// Settings → Relay (`protocol::personal_relay_choice`). Plain functions with
// no engine import, so tests can run them.

/** Where the phone keeps its personal relay address (trimmed, as typed and
    checked). Only this page's own settings write it; a computer never sets it. */
export { RELAY_KEY } from "./keys";

/** The core's `MAX_RELAY_ADDRESS`, and the desktop's (ui/settings-panel.tsx). */
export const MAX_RELAY_ADDRESS = 255;

/** Why a typed personal relay address cannot be saved, or "" when it can.
    The same rules and words as the core's `personal_relay_choice` and the
    desktop's `relayProblem`; the engine checks again and alone knows the
    shared public relays. Empty is allowed: it clears the choice. */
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

/** What saving the field stores: the trimmed address, or null when there is
    nothing to save (a problem, or no change from `chosen`). */
export function relayToSave(text: string, chosen: string): string | null {
  const next = text.trim();
  return relayProblem(next) || next === chosen ? null : next;
}

/** The stored choice as text: anything else (storage edited by hand) is none. */
export const storedRelay = (stored: unknown): string =>
  typeof stored === "string" ? stored.trim() : "";

export const PHONE_RELAY_HELP =
  "Bloop tries direct paths first, then this relay, and the public relays only if it cannot be reached. This phone needs a place on the relay’s allowlist; no password is stored.";

/** Words for how a save ended, shown under the field. */
export const RELAY_SAVED = {
  set: "Saved. This phone now uses your relay.",
  cleared: "Cleared. This phone uses the relays Bloop comes with.",
  later: "Saved. Bloop starts using it the next time it opens.",
  busy: "Wait until no files are moving, then save again.",
  unsaved: "This browser won’t save settings, so nothing changed.",
} as const;

type RelayEngine = { use_relay?(choice: string): string };

/** Hand the engine the personal relay kept on this phone before it starts,
    so its home and the relays it tries follow the desktop's rule. Anything
    that is not a string, an engine built before the choice existed, or an
    address the engine refuses leaves the build's relays in use: a bad stored
    value never stops the phone from starting. Returns whether a personal
    relay is in use. */
export function applyPersonalRelay(engine: unknown, stored: unknown): boolean {
  const use = (engine as RelayEngine | null | undefined)?.use_relay;
  if (typeof use !== "function") return false;
  const choice = typeof stored === "string" ? stored : "";
  try {
    return use.call(engine, choice) !== "";
  } catch {
    // Refused: make sure an earlier choice in this page does not linger.
    try {
      use.call(engine, "");
    } catch {
      /* the build's relays stay */
    }
    return false;
  }
}

/** Ask the engine whether it would take `choice`, without changing what the
    running page uses: the engine's own refusal (for example a shared public
    relay) is returned as text, "" when it takes it. Whatever was kept before
    is handed back afterwards. An engine without the hook takes anything the
    page's own check passed. */
export function engineRelayProblem(
  engine: unknown,
  choice: string,
  kept: unknown,
): string {
  const use = (engine as RelayEngine | null | undefined)?.use_relay;
  if (typeof use !== "function") return "";
  let problem = "";
  try {
    use.call(engine, choice);
  } catch (e) {
    problem =
      (e instanceof Error ? e.message : typeof e === "string" ? e : "") ||
      "That is not a relay address";
  }
  applyPersonalRelay(engine, kept);
  return problem;
}
