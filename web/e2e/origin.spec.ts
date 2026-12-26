// Offline check of the permanent-address rule. Pure functions; no browser,
// network or pairing.
import { expect, test } from "@playwright/test";
import { checkOrigin, lockedOrigin, onLockedOrigin } from "../origin.ts";

test("accepts only a plain https address", () => {
  expect(lockedOrigin("https://app.example.org")).toBe(
    "https://app.example.org/",
  );
  expect(lockedOrigin(" https://app.example.org:8443/ ")).toBe(
    "https://app.example.org:8443/",
  );
  // Returned in the browser's own origin form, so the boot check can match.
  expect(lockedOrigin("https://App.Example.org")).toBe(
    "https://app.example.org/",
  );
  expect(lockedOrigin("https://app.example.org:443")).toBe(
    "https://app.example.org/",
  );
  expect(lockedOrigin("https://App.Example.org:443/")).toBe(
    "https://app.example.org/",
  );
  expect(lockedOrigin("https://app.example.org:08443")).toBe(
    "https://app.example.org:8443/",
  );
  expect(onLockedOrigin("https://App.Example.org:443", "https://app.example.org")).toBe(true);
  for (const bad of [
    "https://app.example.org:0",
    "https://app.example.org:99999",
    "",
    "http://app.example.org",
    "https://",
    "https://user:pw@app.example.org",
    "https://app.example.org/a//b/",
    "https://app.example.org/../b/",
    "https://app.example.org/./b/",
    "https://app.example.org/a%2fb/",
    "https://app.example.org/a b/",
    "https://app.example.org/a\\b/",
    "https://app.example.org/bloop/?code=1",
    "https://app.example.org/bloop/#key",
    "https://app.example.org/?code=1",
    "https://app.example.org/#key",
    "https://app example.org",
    "https://-app.example.org",
    "https://app.example.org.",
    "javascript:alert(1)",
  ])
    expect(lockedOrigin(bad), bad).toBeNull();
  expect(lockedOrigin(undefined)).toBeNull();
});

test("a malformed address always stops the build", () => {
  expect(() => checkOrigin("http://app.example.org", false)).toThrow(
    /BLOOP_WEB_ORIGIN/,
  );
  expect(() => checkOrigin("https://a.example.org/x?y", true)).toThrow();
});

test("the app runs only on the origin it was built for", () => {
  const locked = "https://app.example.org/";
  expect(onLockedOrigin(locked, "https://app.example.org")).toBe(true);
  expect(onLockedOrigin(locked, "https://other.example.org")).toBe(false);
  expect(onLockedOrigin(locked, "http://app.example.org")).toBe(false);
  expect(onLockedOrigin(locked, "https://app.example.org:8443")).toBe(false);
  expect(onLockedOrigin(locked, "https://app.example.org.evil.test")).toBe(
    false,
  );
  // A build that named no address enforces nothing.
  expect(onLockedOrigin("", "http://localhost:4173")).toBe(true);
  expect(onLockedOrigin(undefined, "http://localhost:4173")).toBe(true);
  // A corrupt embedded value fails closed.
  expect(onLockedOrigin("http://app.example.org", "http://app.example.org")).toBe(
    false,
  );
});

test("a missing address stops only a release build", () => {
  expect(checkOrigin(undefined, false)).toBeNull();
  expect(checkOrigin("  ", false)).toBeNull();
  expect(() => checkOrigin(undefined, true)).toThrow(/release build/);
  expect(checkOrigin("https://app.example.org", true)).toBe(
    "https://app.example.org/",
  );
});

test("an address may name a folder, with or without its last slash", () => {
  for (const given of [
    "https://subasio-api.github.io/bloop",
    "https://subasio-api.github.io/bloop/",
    " https://Subasio-API.github.io:443/bloop// ",
  ])
    expect(lockedOrigin(given), given).toBe(
      "https://subasio-api.github.io/bloop/",
    );
  // A path is case-sensitive, unlike the host.
  expect(lockedOrigin("https://app.example.org:8443/Apps/bloop")).toBe(
    "https://app.example.org:8443/Apps/bloop/",
  );
});

test("a build for a folder runs only inside that folder", () => {
  const locked = "https://subasio-api.github.io/bloop/";
  for (const ok of ["", "index.html", "?x=1", "#x", "index.html?x=1#y"])
    expect(onLockedOrigin(locked, locked + ok), ok).toBe(true);
  for (const bad of [
    "https://subasio-api.github.io/",
    "https://subasio-api.github.io/other/",
    "https://subasio-api.github.io/bloop-two/",
    "https://other.github.io/bloop/",
    "http://subasio-api.github.io/bloop/",
    "not an address",
  ])
    expect(onLockedOrigin(locked, bad), bad).toBe(false);
});

// The computer's QR code and the published phone app must name one address.
test("the desktop default and the Pages build name the same address", async () => {
  const { readFileSync } = await import("node:fs");
  const want = "https://subasio-api.github.io/bloop/";
  expect(readFileSync("src-tauri/src/main.rs", "utf8")).toContain(
    `const PHONE_WEB_ADDRESS: &str = "${want}";`,
  );
  expect(readFileSync(".github/workflows/pages.yml", "utf8")).toContain(
    `BLOOP_WEB_ORIGIN: ${want}`,
  );
});
