// How a path is named on screen, and the one calm hint for a slow one. The
// core names paths "LAN", "Direct", "Personal relay" or "Encrypted relay";
// these are shown only and decide nothing about which path is used.

/** The shared public relay is the slow last fallback, so it says so. Every
 *  other name is shown as the core gave it. */
export function routeLabel(route: string | undefined): string {
  const r = route?.trim() ?? "";
  return r === "Encrypted relay" ? "Relay (slower)" : r;
}

/** Below this much left to move, a slow relay finishes soon enough anyway. */
export const HINT_BYTES = 50_000_000;

export const SLOW_HINT =
  "Using a slower shared relay. For full speed, put both devices on the same Wi-Fi or a phone hotspot.";

export type RouteJob = {
  route?: string;
  state: string;
  total: number;
  done: number;
};

/** Suggest the same network only while a large transfer is still moving over
 *  the public relay. The own (personal) relay and direct paths are fast, so
 *  they never get the hint. */
export function slowRouteHint(j: RouteJob): string {
  if (routeLabel(j.route) !== "Relay (slower)") return "";
  if (!["Transferring", "Awaiting acceptance"].includes(j.state)) return "";
  return j.total - j.done >= HINT_BYTES ? SLOW_HINT : "";
}

/** The phone's version of the same hint. Its engine reports whether the path is
 *  direct and whether a relay is the owner's own, not a route name. */
export function slowPhoneHint(t: {
  state: string;
  direct?: boolean;
  personal?: boolean;
  total?: number;
  done?: number;
}): string {
  if (!["Sending", "Receiving"].includes(t.state)) return "";
  if (t.direct !== false || t.personal === true) return "";
  return (t.total ?? 0) - (t.done ?? 0) >= HINT_BYTES ? SLOW_HINT : "";
}
