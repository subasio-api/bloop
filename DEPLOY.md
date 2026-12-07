# Deploying Bloop

Two pieces: the **signal Worker** (Cloudflare Workers + Durable Object) and the **web app** (Cloudflare Pages). Nothing here has been deployed yet. You run these steps.

Desktop releases, and having Pages deploy itself on every push to `main`, are in [RELEASING.md](RELEASING.md). If you want the automatic deploy, stop after step 6 here and continue there: steps 7 and 8 make a Pages project that can't be connected to GitHub later.

## Secrets and variables

| Name                 | Where                                      | Required      | What it is                                                                                                                       |
| -------------------- | ------------------------------------------ | ------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `ICE_TOKEN_SECRET`   | Worker secret                              | **yes**       | Random string that signs the 5-minute `/ice` tokens. If unset, the Worker uses a public dev constant, which is not safe.         |
| `TURN_KEY_ID`        | Worker secret                              | for TURN      | Id of the Cloudflare Realtime TURN key. Without it (and the token below), `/ice` returns STUN only and strict networks may fail. |
| `TURN_KEY_API_TOKEN` | Worker secret                              | for TURN      | API token of that TURN key.                                                                                                      |
| `RELAY_MODE`         | Worker variable or secret                  | no            | `turn` (default) or `do-relay`. Use `do-relay` if you can't get TURN free: strict networks then pass encrypted data through the room's server. |
| `VITE_SIGNAL_HOST`   | `web/.env.production.local` or environment | **yes** (web) | Host of the deployed Worker, no `https://`. Baked into the web build.                                                            |
| `PAGES_PROJECT`      | `web/.env.production.local` or environment | **yes** (web) | Your Pages project name, e.g. `bloop-yourname`. Plain `bloop` is likely taken.                                                   |

## Checklist

1. `npm install` and `npx wrangler login` (opens a browser; use your Cloudflare account).
2. Run `npm run lint`, `npm run test` and `npm run build` and confirm they pass.
3. Create a **Cloudflare Realtime TURN key** (optional but recommended for eduroam and other strict networks):
   Cloudflare dashboard → **Realtime** → **TURN Server** → **Create**. Copy the **Key ID** and **API token** (the token is shown once).
4. Generate a signing secret, e.g. `node -e "console.log(require('crypto').randomBytes(32).toString('base64url'))"`.
5. Deploy the Worker: `npm run deploy:signal`. Note the URL it prints (`bloop-signal.<account>.workers.dev`).
6. Set the secrets (each command prompts for the value):
   ```
   cd signal
   npx wrangler secret put ICE_TOKEN_SECRET
   npx wrangler secret put TURN_KEY_ID
   npx wrangler secret put TURN_KEY_API_TOKEN
   cd ..
   ```
   Skip the two TURN ones if you skipped step 3, and run `npx wrangler secret put RELAY_MODE` with the value `do-relay` instead. Changing it later needs no code change.
7. Copy `web/.env.production.example` to `web/.env.production.local`. Set `VITE_SIGNAL_HOST` to the Worker host from step 5 and `PAGES_PROJECT` to a unique name.
8. Deploy the web app: `npm run deploy:web`. The first run asks to create the Pages project; accept. It builds with your signal host and uploads `web/dist`.
9. Open the Pages URL on two devices (HTTPS is required for crypto and the service worker). Create a room on one, join from the other, and send a file.
10. Test on a strict network (eduroam): both devices on it, join, send a file. If it fails and TURN is configured, check `npx wrangler tail` in `signal/` for `/ice` errors (401 means a stale token; 429 the per-room limit).
11. Optional: add a custom domain under Pages → Custom domains.

## Notes

- Every web rebuild must have `VITE_SIGNAL_HOST` set. A build without it points at the page's own host, which only works with the dev proxy.
- The desktop app (`npm run desktop:build`) also needs `VITE_SIGNAL_HOST` in the build environment.
- The web build writes a strict Content-Security-Policy to `web/dist/_headers`, which Cloudflare Pages applies. It allows the app to talk only to itself and to `VITE_SIGNAL_HOST`, so rebuild if the Worker's host changes. The desktop build carries the same policy inside its page, which is why `tauri.conf.json` says `"csp": null`. The rules are in `web/src/lib/csp.ts`. If you turn on a Cloudflare feature that adds scripts to your pages (Web Analytics, Rocket Loader), the policy will block it: leave those off.
- The Worker allows any origin on `/ice` (it is protected by the signed token, not by origin).
- Redeploying the Worker doesn't drop secrets. Rotating `ICE_TOKEN_SECRET` invalidates tokens already issued (clients refetch on reconnect).
