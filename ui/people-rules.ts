// Pure decisions behind the Friends & Devices list. The core owns every trust
// rule; this only chooses which controls to show and which single change each
// button sends, so it can be checked without a window.
export type Alert = {
  what: "device" | "root";
  person: string;
  name: string;
  old: string;
  new: string;
};
export type PermKey =
  | "auto_accept"
  | "away_hold"
  | "message"
  | "interact"
  | "clipboard";
type PermSet = Record<PermKey, boolean>;
export type PersonRules = {
  offered: PermSet;
  perms: PermSet;
  root_claim: string | null;
  effective: PermSet;
  hold_paused: boolean;
  muted: boolean;
};

export const GIB = 2 ** 30;

/** What each button on a key-change banner sends. Nothing is trusted until
 * one of these is chosen. */
export function alertActions(a: Alert): {
  confirm: Record<string, unknown>;
  reject: Record<string, unknown>;
} {
  return a.what === "root"
    ? {
        confirm: { do: "confirm-root", person: a.person },
        reject: { do: "reject-root", person: a.person },
      }
    : {
        confirm: { do: "confirm-key", key: a.new },
        reject: { do: "reject-key", key: a.new },
      };
}

/** Permission switches shown for a person: only those their tier offers.
 * They are locked while an identity change is unresolved. */
export function switches(
  p: PersonRules,
  all: [PermKey, string][],
): { key: PermKey; perm: string; on: boolean; locked: boolean }[] {
  return all
    .filter(([k]) => p.offered[k])
    .map(([k, perm]) => ({
      key: k,
      perm,
      on: p.perms[k],
      locked: !!p.root_claim,
    }));
}

/** Hold-space choices, never above the global cap. */
export function quotaChoices(total: number): number[] {
  return [GIB / 2, GIB, 2 * GIB, 5 * GIB, 10 * GIB].filter((q) => q <= total);
}

export const DAY = 24 * 60 * 60 * 1000;
/** How long unreviewed held files may be kept. */
export const EXPIRY_CHOICES = [1, 3, 7, 14, 30].map((d) => d * DAY);

/**
 * When held files are deleted unreviewed: the person's own expiry, or the
 * sender's shorter hint if it is sooner. Mirrors the core, which applies both.
 * `person` is unknown for a device that is no longer listed; the 7-day default
 * applies then. This is shown only; the core does the deleting.
 */
export function heldExpiresAt(
  heldAt: number,
  hintMs: number | undefined,
  person: number | undefined,
): number {
  const limit = person ?? 7 * DAY;
  return heldAt + (hintMs && hintMs > 0 ? Math.min(limit, hintMs) : limit);
}

/** "Kept for 6 more days" style text for a held transfer. */
export function expiryText(expires: number, now: number): string {
  const left = expires - now;
  if (left <= 0) return "Expires soon";
  if (left <= 60 * 60 * 1000) return "Expires within the hour";
  const hours = Math.ceil(left / (60 * 60 * 1000));
  if (hours < 48) return `Expires in ${hours} ${hours === 1 ? "hour" : "hours"}`;
  const days = Math.ceil(left / DAY);
  return `Expires in ${days} days`;
}

/** Whether the "Pause holding" control appears at all. */
export const canPauseHold = (p: PersonRules) => p.effective.away_hold;

/** Short status words after a person's tier, in display order. */
export function badges(p: PersonRules): string[] {
  const out: string[] = [];
  if (p.muted) out.push("Muted");
  if (p.effective.away_hold && p.hold_paused) out.push("Holding paused");
  if (p.root_claim) out.push("Identity changed");
  return out;
}

type Action = Record<string, unknown>;

/** Flips one permission. A locked switch sends nothing at all, even if the
 * disabled checkbox were somehow toggled. */
export function toggle(
  person: string,
  s: { perm: string; on: boolean; locked: boolean },
): Action | null {
  return s.locked ? null : { do: "permission", person, perm: s.perm, on: !s.on };
}

/** One-click safety controls. Each sends exactly one change. */
export const mute = (person: string, muted: boolean): Action => ({
  do: "mute",
  person,
  on: !muted,
});
export const pauseHold = (person: string, paused: boolean): Action => ({
  do: "pause-hold",
  person,
  on: !paused,
});
export const revoke = (key: string): Action => ({ do: "revoke", key });
export const remove = (person: string): Action => ({ do: "remove", person });

/** Changes one hold limit and keeps the other as it is. */
export function holdLimits(
  person: string,
  now: { quota: number; expiry_ms: number },
  next: { quota?: number; expiry_ms?: number },
): Action {
  return {
    do: "hold-limits",
    person,
    quota: next.quota ?? now.quota,
    expiry_ms: next.expiry_ms ?? now.expiry_ms,
  };
}
