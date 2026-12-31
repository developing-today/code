# id-nav — the hosted nav executor (#32882)

A TypeScript Cloudflare Worker that answers the graph-navigation
wire protocol from a synced snapshot of a node's event store. Drew's
substrate decision (2026-12-28, recorded on #32882): this Worker over
hosting the Rust binary.

## How it fits together

- The node exports its note graph with `id nav-export` (#34994): a
  stamped envelope `{snapshot_version, exported_at, graph}` in the
  `--graph` wire form.
- `scripts/publish-snapshot.sh` uploads the envelope to the
  `id-nav-snapshots` R2 bucket (`SNAPSHOTS` binding) as `current.json`
  (`SNAPSHOT_KEY`).
- This Worker loads `current.json`, rebuilds the typed graph through
  the same checked inserts the Rust side uses, and answers
  `POST /v1/nav` through a line-for-line port of the Rust executor
  (`crates/id-core/src/graph/navigation.rs` +
  `navigation_wire.rs`). The mcpx id-mcp adapter is the caller; its
  payload contract lives in `src/payload.ts`.
- Auth: the mcpx id-nav service token as a bearer
  (`ID_NAV_SERVICE_TOKEN`, provisioned per version by the release
  workflow from the Secrets Door). Unset or mismatched fails closed
  (`401 {"error":"unauthorized"}`, checked in constant time over
  SHA-256 digests).

## Bindings and configuration

From `wrangler.toml` (Worker name `id-nav`, entry `src/index.ts`,
`compatibility_date = "2026-08-01"`, `workers_dev = true`) and
`Env` in `src/index.ts`:

| Binding / var          | Type               | Notes                                                                                  |
| ---------------------- | ------------------ | -------------------------------------------------------------------------------------- |
| `SNAPSHOTS`            | R2 bucket binding  | Binds `id-nav-snapshots`; reads `SNAPSHOT_KEY = "current.json"`.                       |
| `VERSION`              | String var         | Set to `"0.1.0"` in `wrangler.toml` (falls back to `"dev"` in `src/index.ts` if unset). |
| `ID_NAV_SERVICE_TOKEN` | Secret (optional)  | Bearer token for `POST /v1/nav`; unset or empty fails closed (`401`).                  |

## The oracle

For a fixed snapshot, this Worker's answers must equal the Rust
executor's answers over the same snapshot — byte-for-byte, cursors
included. The shared fixtures in `test/fixtures/` are generated and
verified by `crates/id-core/tests/nav_fixture_parity.rs`
(`NAV_FIXTURE_GEN=1` regenerates after an intentional executor
change) and replayed by `test/parity.test.ts`.

## Operations

Routes (`src/index.ts`):

- `POST /v1/nav` → wire response JSON with `x-id-nav-snapshot: <exported_at>`
  (a republished snapshot changes answers and stamp on the next request
  whenever the R2 object's etag moves).
- `GET /version` and `GET /` → `200 {"service":"id-nav","version":...}`
  (the release health gate reads the deployed commit SHA from `version`).
- `GET /healthz` → `200 {"ok":true}`.
- Any other method/path → `404 {"error":"not_found"}`.

Error responses (`src/index.ts`):

- `401 {"error":"unauthorized"}` — `ID_NAV_SERVICE_TOKEN` unset or
  bearer token mismatch on `POST /v1/nav`.
- `400 {"result":"error","code":"bad-request","message":...}` —
  non-JSON body or payload rejected by `payloadToWireRequest`.
- `503 {"error":"snapshot_unavailable"}` — `current.json` missing from
  `SNAPSHOTS`.
- `503 {"error":"snapshot_invalid"}` — snapshot envelope failed to
  parse or `buildGraph` rejected the graph (never a guessed answer).

Host snapshot publishing (#34996):

- `scripts/publish-snapshot.sh --snapshot PATH [--bucket NAME] [--key KEY] [--dry-run]`
  validates `"snapshot_version": 1` and uploads the envelope to R2
  (defaults: bucket `id-nav-snapshots`, key `current.json`).
- `scripts/publish-from-node.sh` copies the live event store and node
  key into a scratch directory so `id nav-export` never opens the
  running `id serve` store, then calls `publish-snapshot.sh`.
- `scripts/publish-hourly.sh` and `scripts/publish-via-sudo.sh` are
  driven by `systemd/id-nav-publish.timer` (`OnCalendar=*-*-* *:07:00`,
  `Persistent=true`, `RandomizedDelaySec=5min`) and
  `systemd/id-nav-publish.service` (`TimeoutStartSec=10min`).

Releases run through `.github/workflows/id-nav-auto-release.yml`
(shared `cf-worker-version-release.sh` machinery, exact-SHA gate,
rollback by version id; `release-version.mjs` checks the uploaded
version's bindings before promotion).
