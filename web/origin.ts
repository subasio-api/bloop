// The phone web address is permanent: browser storage, including the phone's
// identity key, belongs to it. Changing it later disconnects every paired
// phone. This accepts `https://host[:port]`, alone or with a folder such as
// `/bloop/`, the same rule as `phone_app_address` in src-tauri/src/main.rs, and
// returns it with one trailing slash. It returns null for anything else: http,
// credentials, a query, a fragment, or a path that could read two ways.
export function lockedOrigin(raw: string | undefined | null): string | null {
  const text = raw?.trim() ?? "";
  if (!text.startsWith("https://")) return null;
  const [host, ...folders] = text
    .slice("https://".length)
    .replace(/\/+$/, "")
    .split("/");
  const plain = (f: string) =>
    /^[A-Za-z0-9._~-]+$/.test(f) && f !== "." && f !== "..";
  if (!folders.every(plain)) return null;
  const colon = host.lastIndexOf(":");
  const port = colon >= 0 ? host.slice(colon + 1) : "";
  const hasPort = /^\d+$/.test(port);
  const name = hasPort ? host.slice(0, colon) : host;
  const valid =
    /^[A-Za-z0-9.-]+$/.test(name) && !/^[.-]|[.-]$/.test(name);
  if (!valid) return null;
  // Return the address in the browser's own form (`location.href`): lower-case
  // host, and no port when it is the https default, so the boot check matches.
  let suffix = "";
  if (hasPort) {
    const n = Number(port);
    if (n < 1 || n > 65535) return null;
    if (n !== 443) suffix = `:${n}`;
  }
  const path = folders.map((f) => `${f}/`).join("");
  return `https://${name.toLowerCase()}${suffix}/${path}`;
}

// Whether the page runs at the address it was built for. An empty locked value
// means the build named none (local and offline builds), so nothing is
// enforced. Otherwise the running address (`location.href`) must be inside it:
// a copy served from anywhere else would have its own, empty identity store.
export function onLockedOrigin(
  locked: string | undefined | null,
  running: string,
): boolean {
  if (!locked) return true;
  const want = lockedOrigin(locked);
  if (want === null) return false;
  try {
    const { origin, pathname } = new URL(running);
    return `${origin}${pathname}`.startsWith(want);
  } catch {
    return false;
  }
}

// What the web build does with BLOOP_WEB_ORIGIN. Unset is fine for local and
// offline builds, but a release build (BLOOP_RELEASE=1) must name its address.
// A value that is set but malformed always stops the build.
export function checkOrigin(
  raw: string | undefined,
  release: boolean,
): string | null {
  if (raw === undefined || raw.trim() === "") {
    if (release)
      throw new Error(
        "BLOOP_WEB_ORIGIN is required for a release build. Set the permanent https address of the phone app. Changing it later disconnects every paired phone.",
      );
    return null;
  }
  const origin = lockedOrigin(raw);
  if (!origin)
    throw new Error(
      "BLOOP_WEB_ORIGIN must be a plain https://host[:port]/ address, with or without a folder such as /bloop/, and no login, query or fragment.",
    );
  return origin;
}
