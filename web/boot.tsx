import { createRoot } from "react-dom/client";
import { Shell } from "./main";
import { onLockedOrigin } from "./origin";

const root = createRoot(document.getElementById("root")!);
const notice = (title: string, text: string) =>
  root.render(
    <main>
      <h1>{title}</h1>
      <p>{text}</p>
    </main>,
  );

if (!onLockedOrigin(__BLOOP_ORIGIN__, location.origin)) {
  // Browser storage belongs to the origin, so a copy served from elsewhere
  // would start with no identity and no paired computers. Start nothing.
  notice(
    "Wrong address",
    `Bloop for phones lives at ${__BLOOP_ORIGIN__}. Open it there; this copy does not hold your pairing.`,
  );
} else {
  if (import.meta.env.PROD) void navigator.serviceWorker?.register("./sw.js");
  // Two copies would answer for the same phone.
  if (navigator.locks)
    void navigator.locks.request("bloop", { ifAvailable: true }, (lock) => {
      if (!lock) {
        notice("Bloop is already open", "Use the other tab or the app.");
        return;
      }
      root.render(<Shell />);
      return new Promise(() => {});
    });
  else root.render(<Shell />);
}
