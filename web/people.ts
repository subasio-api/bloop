// What the phone says about who a saved computer is. Read-only: the phone
// holds no People data of its own and changes no trust. Every computer paired
// with this phone was connected by the person's own code, so it is shown as
// one of their own devices (tier 2, "Paired Device"). Friends, tiers above it
// and key-change warnings live on the computer, which the phone cannot see,
// so nothing here claims them.
import { safety } from "./flow";

export type Standing = {
  tier: 2;
  /** Short label for the row. */
  label: string;
  /** One plain sentence for what that means on this phone. */
  detail: string;
  /** The code to compare with the one on the computer. */
  code: string;
};

export function standing(id: string): Standing {
  return {
    tier: 2,
    label: "Your device",
    detail:
      "Connected with your own code. Bloop on this phone still asks before it saves anything.",
    code: safety(id),
  };
}
