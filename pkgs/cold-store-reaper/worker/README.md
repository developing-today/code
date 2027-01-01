# cold-store-rehydrator (Worker)

The read path of the Drive cold store (design section 6): given an object's
sha256, pull its zstd frame out of its Drive bundle by byte range,
decompress it, verify the hash, and return the original bytes. This is the
v1 slice — it serves the object on the same request; filling R2 first and
flipping the manifest state back to `hot` belong to the caller's layer.

## Endpoints

| Route                 | Auth                                         | Result                                                                                                                     |
| --------------------- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `GET /health`         | none                                         | `{"ok": true}`                                                                                                             |
| `GET /version`        | none                                         | `200` + `{"ok": true, "service": "cold-store-rehydrator", "version": "<VERSION or unknown>"}`; `405` on non-`GET` (#15793) |
| `GET /fetch/<sha256>` | `Authorization: Bearer <REHYDRATOR_API_KEY>` | `200` + object bytes; `401` without the key; `404` unknown sha; `502` on any Drive/decode/hash failure                     |

Successful fetches carry `X-Cold-Store-Sha256`, `X-Cold-Store-Bundle`, and
`Content-Length` headers. Bytes are **never** returned unverified — a sha256
mismatch after decompression is a 502, not a best-effort serve.

## How it works

1. The Worker looks the sha up in the D1 binding **MANIFEST** (database
   `cold-store-manifest`): `objects → members → bundles` yields the Drive
   file id, the frame's offset/length inside the bundle, and the object's
   expected sha256/size. The manifest is kept current by the reaper's
   `cold-store sync-manifest`.
2. The job is handed to the Durable Object **BUNDLE_FLIGHT**, keyed by
   bundle id (`idFromName(bundle_id)`). One instance per bundle
   single-flights concurrent work: identical concurrent member requests
   join one in-flight Drive pull; the Google access token is cached in DO
   storage until ~60 s before expiry.
3. Inside the DO: refresh-token exchange at
   `https://oauth2.googleapis.com/token`, then
   `GET https://www.googleapis.com/drive/v3/files/<id>?alt=media` with
   `Range: bytes=<offset>-<offset+frame_length-1>`. The single frame is
   decompressed with [fzstd](https://www.npmjs.com/package/fzstd)
   (pure-JS, decompress-only) and sha256-verified.

## Layout

```
src/index.js      Worker entry point + BundleFlight Durable Object
src/decoder.js    the one zstd-frame decoder (fzstd) — shared with the proof test
test/             npm test runs 10 Node test scripts: config-parity,
                  staging-evidence, run-local-proof (packs a real bundle with
                  the Python reaper, decodes a member frame with src/decoder.js,
                  and asserts sha256), range-ignored, bounded-decompress,
                  token-response, token-response-properties, job-body,
                  version-route, and version-stamp
dist/worker.js    esbuild bundle — local build output; the deploy
                  artifact is the flake package build (package.nix)
wrangler.toml     local-development binding configuration
cloudflare.config.ts  deployment configuration, parity-tested against
                      wrangler.toml for the deployed bindings/migration
package.nix       the bundle as a flake package (lockfile-pinned deps)
deploy.sh/.mjs    the deploy app: cf Workers Versions API upload/promote
```

## Build

```sh
npm ci
npm run build     # esbuild -> dist/worker.js (single self-contained file)
npm test          # 10 Worker tests incl. local frame-decode proof (needs python3 + zstd CLI)
```

Commit `package.json`, `package-lock.json`, and `src/` together. The
committed `dist/` is a convenience copy for local inspection only —
deploys upload the flake-built bundle, never the committed one.

## Production releases

Changes on `main` touching `pkgs/cold-store-reaper/worker/**` or
`.github/workflows/cold-store-rehydrator-deploy.yml`, as well as manual
`workflow_dispatch` runs, trigger `.github/workflows/cold-store-rehydrator-deploy.yml`,
which delegates directly to `.github/workflows/cf-worker-versions-release.yml`
(`worker: cold-store-rehydrator`, `operation: deploy`, `driver=cf`). That
reusable workflow runs the build and tests, keeps the current version at 100%,
stages the candidate at 0%, requires `/health` and `/version` to report the
exact merge SHA, promotes only after that gate, and records the deployed commit
in `pm-stack/platform/workers.json`.
To roll back, dispatch `.github/workflows/cf-worker-versions-release.yml`
from `main`, choose `cold-store-rehydrator`, select `rollback`, and enter the
version id.

## Deploy (GitHub Actions, staging gate required)

The deployment sequence is **upload → private staging → promote**. The
`cold-store-rehydrator-upload` workflow builds the lockfile-pinned bundle,
uploads that exact `worker.js` as the `cold-store-rehydrator-bundle` artifact,
and uploads a git-SHA-tagged immutable version with the pinned `cf` binary.
It captures the currently serving deployment before upload and checks that
it is unchanged afterward. Uploading a version does not change traffic.

Cloudflare does not generate Version URLs for Workers with Durable Objects.
This Worker uses `BUNDLE_FLIGHT`, so the upload workflow does not assign a
preview alias, send requests to a purported preview URL, enable public
preview access, or use production refresh secrets for test traffic. The
trusted `.github/workflows/cold-store-rehydrator-private-staging.yml`
workflow takes the successful upload run ID, validates its version record,
checks out the uploaded source SHA, and deploys the exact bundle artifact to
the separate staging Worker and D1. It runs the staging smoke checks and
uploads a `cold-store-rehydrator-private-staging-evidence` artifact bound to
the upload run, version ID, and source SHA. Staging uses isolated resources
and no production secrets.

After private staging succeeds, the
`cold-store-rehydrator-promote` workflow takes both run IDs, verifies the
evidence contract and that the serving baseline has not changed, then
promotes the uploaded version. Missing or mismatched evidence keeps
promotion fail-closed.

Promotion compares the current serving deployment fingerprint with the exact
baseline captured by the successful upload run. It refuses a stale or
malformed artifact and refuses to promote a version unless its tag matches
the uploaded source SHA, and refuses a version missing any existing secret
binding names. The deploy app itself accepts promotion only from the trusted
GitHub workflow after its staging evidence checks; a local operator
invocation cannot bypass this gate.
Runtime secret values are never fetched or copied by these workflows; the
Worker continues to use its existing Cloudflare secret bindings. The D1 and
Durable Object bindings, the existing SQLite `BundleFlight` class, the
original `workers.dev` route, and storage are retained unchanged.

Actions require the protected GitHub environment
`cold-store-rehydrator-production`, a required reviewer, the dedicated
Worker-scoped environment secret `COLD_STORE_REHYDRATOR_CF_API_TOKEN`, and
the environment variable `COLD_STORE_REHYDRATOR_CF_ACCOUNT_ID`. The token
needs only Workers Scripts read/edit permissions for this Worker’s version
upload, inspection, and deployment. The secret is available only to the
trusted `main` dispatch job step; no PR workflow has access to it.

For local operator use, `deploy.sh` keeps the existing SOPS account-ID and
Bitwarden token lookup (`cloudflare.api-token-day-to-day`, overridable with
`CSR_CF_TOKEN_SECRET`), or accepts explicit `CLOUDFLARE_ACCOUNT_ID` and
`CLOUDFLARE_API_TOKEN` environment values. Runtime API and Google refresh
secrets are not fetched or copied. Local no-argument invocation uploads an
immutable version. Promotion/rollback is available only through the trusted
workflow after private staging passes.

## Secret maintenance

The deploy app no longer provisions or rotates the Worker's runtime
secrets: it never fetches or copies their values. Before promotion it
verifies that the version carries the existing secret bindings —
`REHYDRATOR_API_KEY`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`,
`GOOGLE_REFRESH_TOKEN` — and refuses a version missing any of them. The
bindings themselves live on the Worker in Cloudflare and are maintained
outside this app.

Until `sync-manifest` has run at least once against a manifest containing
verified bundles, every `/fetch/<sha>` is a well-formed 404.

## Schedule & CI registry alignment

Cross-reference with `doc/fleet-schedule-registry.md` (Surface 1, Surface 2b, Surface 4, and Surface 7, #17379, #15793, #5767, #1427):

- **Worker cron triggers:** none (`wrangler.toml` and `cloudflare.config.ts` stay in parity via `test/config-parity.test.mjs`, with no `[triggers]` cron). The Worker is request-driven and polled every 5 minutes (`*/5 * * * *` UTC) by `pm-console-edge` via the `COLD_STORE_REHYDRATOR` service binding (`pm-stack/console/edge/wrangler.jsonc`).
- **Companion host/agent schedules:** `cold-store-eviction-scan` (`weekly@Mon-06:12:00`), `cold-store-drill.timer` (`OnCalendar=*-*-01 05:12:00`), and `cold-store-nightly.timer` (`OnCalendar=*-*-* 03:12:00`).
- **Nightly CI (`17 7 * * *` UTC + `workflow_dispatch`):** `.github/workflows/cold-store-reaper.yml` runs both the Python suites (`pkgs/cold-store-reaper/tests`) and the Worker local proof (`pkgs/cold-store-reaper/worker/test/run-local-proof.mjs`).
- **Release workflows (not scheduled):** `.github/workflows/cold-store-rehydrator-deploy.yml` (push to `main` touching `pkgs/cold-store-reaper/worker/**` or `.github/workflows/cold-store-rehydrator-deploy.yml`, plus `workflow_dispatch`) and the manual staged sequence (`cold-store-rehydrator-upload.yml`, `cold-store-rehydrator-private-staging.yml`, `cold-store-rehydrator-promote.yml`).
