# Lab Ops Hub — Cloudflare full-stack demo

One Worker that exercises the whole Workers Paid surface at personal scale,
sized to stay inside the $5/mo plan's included amounts ($0 overage by design):

| Primitive                                         | How it's used here                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Workers**                                       | API + routing, queue consumer, cron handler, assets host                                                                                                                                                                                                                                                         |
| **D1** (`DB`, `labops-db`)                        | machines / notes / tasks / files / crawls / usage ledger                                                                                                                                                                                                                                                         |
| **R2** (`FILES`, `labops-files`)                  | uploaded files + full crawl extracts (zero egress fees)                                                                                                                                                                                                                                                          |
| **KV** (`CACHE`)                                  | machines-list cache, refreshed by cron                                                                                                                                                                                                                                                                           |
| **Queues** (`JOBS`, `labops-jobs`)                | async file indexing (SHA-256 + mark indexed in D1)                                                                                                                                                                                                                                                               |
| **Durable Objects** (`LIVE` / `LiveRoom`, SQLite) | live status board: WebSocket presence + broadcast, board persisted in DO SQLite                                                                                                                                                                                                                                  |
| **Containers** (`CRAWLER` / `CrawlerContainerV2`) | on-demand Python URL crawler; starts only when `/api/crawl` is called, `sleepAfter=2m` so idle minutes aren't burned. Worker-side fallback crawler with the same JSON contract if the container is unavailable                                                                                                   |
| **Workers AI** (`AI`)                             | one-click note summarisation (`@cf/meta/llama-3.2-3b-instruct`, free-neuron allowance)                                                                                                                                                                                                                           |
| **Cron Triggers**                                 | `23 4 * * *` (daily 04:23 UTC in `wrangler.jsonc`, `src/index.ts` `scheduled`): trim usage ledger (90d), refresh KV `machines:all` snapshot (`expirationTtl: 3600`); tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 7 (update in the same pass on schedule changes) |
| **Workers Assets** (`ASSETS`)                     | the dashboard in `public/`                                                                                                                                                                                                                                                                                       |
| **Observability**                                 | Workers Logs enabled in `wrangler.jsonc`                                                                                                                                                                                                                                                                         |

## The budget endpoint is the point

`GET /api/budget` reads the Worker's own D1 usage ledger (every request,
write, queue message, DO call, AI call and container run is counted) and
reports month-to-date usage against the Workers Paid included amounts —
so the demo continuously proves it is costing $0 over the $5 plan.
`estimated_overage_usd` is computed from the counted usage (for each
resource with an included amount and a rate, `max(0, used − included) ×
rate`, summed — see `computeBudget` in `src/lib.ts`), and the D1
rows-written count covers every application write path plus the usage
ledger's own rows (one D1 write per usage event, added explicitly).
Cloudflare dashboard analytics remain authoritative; this is a self-check.

## API

**Auth (required):** every `/api/*` route except `GET /api/health`
requires the `API_TOKEN` Worker secret, sent as
`Authorization: Bearer <token>` (the dashboard prompts for it once and
keeps it in `sessionStorage`; WebSocket and file-download calls may pass
`?token=` instead). Unauthenticated calls get 401. If the secret is not
set on the deployment, the API fails closed with 503 — set it before
deploying:

```bash
wrangler secret put API_TOKEN   # one-time per deployment
```

**Crawl targets:** `POST /api/crawl` only fetches public `http:`/`https:`
URLs. Both crawlers (Worker fallback and container, independently)
refuse other schemes, localhost-style names, and private / loopback /
link-local / otherwise non-global IP literals, including redirect
targets in both crawlers. Known residual: validation is on the literal
host — a public hostname that _resolves_ to a private address (DNS
rebinding) is not re-checked.

- `GET /version` — unauthenticated deployed commit stamp (`env.VERSION`, `#15793`, polled by `pm-console-edge`; returns `405` on non-GET)
- `GET /api/health` — binding check + row counts (the only public `/api/*` route)
- `GET /api/budget` — self-counted usage vs included amounts
- `GET|POST /api/machines` — cluster inventory (GET is KV-cached)
- `GET|POST /api/notes`, `POST /api/notes/:id/summarize` — notes + AI summary
- `GET|POST /api/tasks`
- `GET|POST /api/files` (multipart `file`), `GET /api/files/:key` — R2 + queue indexing
- `GET|POST /api/live` — Durable Object board; WebSocket upgrade for live clients
- `POST /api/crawl {url}` — container crawl (or `{"via":"worker"}` to force fallback), full text archived to R2
- `GET /api/crawls`
- Error & fallback responses (`src/index.ts`): missing notes on `POST /api/notes/:id/summarize` return `404`, unhandled handler errors return `500` (`{ error }`), and unmatched paths fall through to static dashboard assets (`env.ASSETS.fetch(req)`)

## Testing

```bash
python3 -m pip install -r container/requirements.txt
npm test   # from pkgs/lab-ops-hub — runs BOTH suites, fails if either fails
```

That one command runs the TypeScript suites (`test/**/*.test.ts`,
including `test/lib.test.ts`, the Worker copy of the crawl validator)
and the Python suites (`test/test_*.py`, including
`test/test_container_validate.py`, the container copy) — the two
validator implementations share one SSRF policy, so both are pinned
together. The Python suite needs the pinned `idna` dependency installed
first: `python3 -m pip install -r container/requirements.txt`. Neither
suite needs `npm install`. CI installs that Python dependency and runs
the same `npm test` command nightly at 07:17 UTC (`17 7 * * *`) and on
`workflow_dispatch` ([`.github/workflows/lab-ops-hub.yml`](../../.github/workflows/lab-ops-hub.yml), tracked in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 4; no `pull_request` trigger — update the registry in the same pass whenever either schedule changes).
Worker-code pushes to `main` (excluding `container/**`,
`container-image.nix`, and `wrangler.jsonc`) also run `npm test` before
release via [`.github/workflows/lab-ops-hub-deploy.yml`](../../.github/workflows/lab-ops-hub-deploy.yml).

## Develop / deploy

```bash
npm install
# one-time resource creation (ids land in wrangler.jsonc)
wrangler d1 create labops-db
wrangler r2 bucket create labops-files
wrangler kv namespace create CACHE
wrangler queues create labops-jobs
npm run db:init        # remote D1 schema
npm run deploy         # deploys the Worker; build/push the Nix image below first
npm run dev            # local dev (containers run via workerd locally too)
```

**Preferred (issue #5767 phase 2):** `nix run .#lab-ops-hub-deploy`
does the whole deploy as one command — builds + pushes the Nix
container image below, then deploys the Worker from the flake package
(`package.nix`, lockfile-pinned deps incl. the pinned wrangler; no
deploy-time `npm install`). It is registered as the `lab-ops-hub`
target of the `deploy` CLI. `-- --dry-run` validates the Worker
config only. The manual sequence below remains the reference for how
the image push works (registry credentials need the account-wide
token — see the known-behaviour notes).

Deploy auth: set `CLOUDFLARE_API_TOKEN` (scoped day-to-day token from
Bitwarden) or use the repo-standard wrapper — never commit a token.
Runtime API auth is separate: the `API_TOKEN` Worker secret above gates
the deployed API itself.

## Container image without a Docker daemon (what this sandbox does)

The Wrangler target references the pre-pushed registry image, so deployment
does not build a Dockerfile. Build and push the image daemon-less:

```bash
# 1. Build the OCI image with Nix (dockerTools) — pinned nixpkgs in container-image.nix
nix build -f container-image.nix --no-link --print-out-paths
#    -> /nix/store/<hash>-lab-ops-hub-crawlercontainer.tar.gz
# 2. Mint temporary registry push credentials (needs the ACCOUNT-WIDE token;
#    the day-to-day token gets Forbidden on this command)
wrangler containers registries credentials --push   # prints a JWT
# 3. Push with crane, username = account id, password = that JWT
#    (docker config auth entry for registry.cloudflare.com)
nix run nixpkgs#crane -- push <image.tar> \
  registry.cloudflare.com/<account-id>/lab-ops-hub-crawlercontainer:v5
# 4. wrangler.jsonc references the registry image (not ./Dockerfile),
#    so `wrangler deploy` needs no Docker at all.
```

The Nix-built `container-image.nix` artifact is the only image build path.
`wrangler.jsonc` points `CrawlerContainerV2` at the matching `:v5` registry
image; `npm run deploy` deploys the Worker configuration but does not build or
push that image.

### Known behaviour (observed 2026-10-20, D1-verified)

- **Root cause #1 (fixed): `:latest` tags are rejected.** Cloudflare
  Containers refuses application creation with "Latest tags are not
  allowed on images" (VALIDATE_INPUT). The config uses the versioned `:v5`
  image.
  Container deploys and `wrangler containers registries credentials`
  both require the account-wide token (day-to-day gets Forbidden).
- **The container DID run** (image v1): it served real 502s from the
  Python app proving the process boots and handles requests. Its
  outbound HTTPS failed with CERTIFICATE_VERIFY_FAILED — a Nix image
  has no CA bundle configured. Fixed two ways in v3: `pkgs.cacert` in
  the image + `SSL_CERT_FILE`, and app.py passes an explicit
  `cafile=` context (glob of the store bundle) so it does not depend
  on runtime env propagation.
- **Root cause #2 (open, platform-side):** from ~19:24Z onward, every
  container start fails fast with "Failed to start container: internal
  error; reference = …" — across v1/v2/v3 images, two applications
  (one deleted + recreated), and two instance names (`crawler-1`,
  `crawler-2`). Starts succeeded before that time on the identical v1
  image. DO instances are sticky: a DO reuses its existing instance
  across rollouts, which is why image bumps appeared to "not take".
  If starts recover, the current config (image `:v5`, instance name
  `crawler-4`) should serve crawls with `source='container'` in D1 —
  that row is the only accepted proof.
- The Worker falls back to its in-Worker crawler on any container error
  and reports `container_error` in the response, so the API never
  hard-fails regardless.

## Containers: FIXED (2026-10-25)

The five-day container start failure (2026-10-20 → 25) is resolved;
`/api/crawl` is container-served again (verified in D1: rows with
source='container' plus container_run usage events). Two stacked causes,
isolated with Cloudflare's official hello-world image
(github.com/cloudflare/hello-world-container-image) in a clean-room
Worker (pkgs/cf-container-hello):

1. **Image shape.** The v3 image (relative `Cmd`, no PATH env, no shell)
   is rejected by the current start path — it failed 3/3 even inside a
   fresh container application, while the official image started
   instantly on both the default and `lite` instance types. Fixed by
   the :v5 image (see container-image.nix header).
2. **Wedged application.** The container application created on
   2026-10-20 (during the incident window) never starts again, even with
   the fixed image. The binding therefore uses a new class,
   `CrawlerContainerV2`, whose application was created fresh; it started
   on the first attempt. The legacy class stays exported (API error
   10064 otherwise) and its orphaned application is left in place,
   unused.

Also unblocked at the same time: the `API_TOKEN` Worker secret (pending
since #441) was generated, filed in Bitwarden Secrets Manager as
`cloudflare.lab-ops-hub-api-token`, and set — so the merged #441 auth
gate is live for the first time.
