# Bloop overnight progress

Baseline: Beam web MVP (phases 0–3) committed before the run.

| Task | Status | Notes |
|---|---|---|
| T1 Rename to Bloop | DONE | Renamed packages (@bloop/*), wrangler bloop-signal, Cargo crate bloop-pake (wasm regenerated), UI, manifest, README, LICENSE, log prefixes, crypto context strings (bloop/v1). Storage: idb-keyval default DB and OPFS names never contained Beam, so nothing to migrate. Installed the Playwright chromium build the lockfile version expects. lint/test/build/e2e pass. |
| T2 Vibrant visual overhaul (light + dark) | DONE | Theme tokens in `web/src/index.css` (light/dark, `data-theme`, set pre-paint by inline script in index.html; sun/moon toggle persists in localStorage `bloop-theme`, follows system until chosen). Lilita One + Nunito via Fontsource. Blob mascot avatars, chunky `.btn`, code tiles, hero band, motion springs, palette confetti, typing dots, colour streak on send. New icon/favicon/theme-color. `npm run contrast` (all pairs AA in both themes; it caught and I fixed real failures: muted text, dark tints, focus ring, dark edges). `npm run shots` writes `screenshots/{light,dark}/` (desktop 1440×900 + phone 390×844; reviewed and fixed overlaps/wrapping/toast placement). Theme toggle e2e added; all e2e pass. Decisions: did not invoke the design skills (they can prompt for input), followed the brief directly; dark device cards use softer tints (`--k`) so text stays AA; screenshots spec only runs via `npm run shots`. |
| T3 Durable rename/merge | DONE | `web/src/store.ts`: state updates first, a synchronous localStorage mirror (`bloop-pref:*`) is written on every change, IndexedDB writes go through an ordered queue, flushed on `visibilitychange` (hidden) and `pagehide`. On load the localStorage copy wins over IndexedDB (it is always at least as new). New e2e "a rename survives an immediate reload" passes 20/20 with `--repeat-each=20`; lint/test/build/e2e pass. |
| T4 Lock down /ice | DONE | Room DO sends an HMAC token (`nameplate.exp.sig`, 5 min) to each member on connect (`ice-token` message). `/ice` needs `Authorization: Bearer <token>`, verifies it (`signal/src/ice.ts`), then asks the room DO if it is live (401 if closed) and under a per-room limit of 30/min (429). No TURN key: STUN only. Secret is `ICE_TOKEN_SECRET` (falls back to a dev-only constant if unset, so T11 must document setting it). Client fetches `/ice` with the token and falls back to public STUN. 10 new unit tests; lint/test/build/e2e pass. |
| T5 ESLint + Prettier | DONE | `eslint.config.js` (flat; typescript-eslint, react-hooks, jsx-a11y) + `.prettierrc.json`. `npm run lint` = ESLint + 3x tsc (exits 0); `npm run format` / `format:check` = Prettier. Pinned ESLint 9 because jsx-a11y doesn't support 10 yet. Whole repo reformatted. Decisions: `jsx-a11y/no-autofocus` off (join and rename inputs focus on purpose); `ignoreRestSiblings` for the `{[k]: _, ...rest}` idiom; Join scanner ref now updated in an effect; one inline disable in Chat.tsx for the unread counter. No warnings. lint/test/build/e2e pass. |
| T6 Firefox + WebKit tests | DONE | Playwright projects chromium/firefox/webkit. Firefox passes the full suite. Playwright's WebKit on Windows has no `RTCPeerConnection`, so all 7 peer-to-peer tests are skipped on webkit (comment + `beforeEach` in `e2e/room.spec.ts`); theme test runs on all three. Fallback added: the app now shows an "unsupported" error ("no WebRTC") instead of hanging, with a webkit-only e2e covering it. Real iPhone Safari still needs the morning phone test. `npm run shots` pinned to chromium. Result: 18 passed, 21 skipped (shots specs + webkit peer tests). lint/test/build pass. |
| T7 Offline QR pairing | | |
| T8 Windows desktop app | | |
| T9 Bluetooth spike | | |
| T10 Android APK | | |
| T11 Deploy preparation | | |
| T12 Final check + MORNING.md | | |

## Run log
- T1 done on branch overnight.
- T2 done on branch overnight.
- T3 done on branch overnight.
- T4 done on branch overnight.
- T5 done on branch overnight.
- T6 done on branch overnight.
