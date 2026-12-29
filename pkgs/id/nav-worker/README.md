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
  `id-nav-snapshots` R2 bucket as `current.json`.
- This Worker loads `current.json`, rebuilds the typed graph through
  the same checked inserts the Rust side uses, and answers
  `POST /v1/nav` through a line-for-line port of the Rust executor
  (`crates/id-core/src/graph/navigation.rs` +
  `navigation_wire.rs`). The mcpx id-mcp adapter is the caller; its
  payload contract lives in `src/payload.ts`.
- Auth: the mcpx id-nav service token as a bearer
  (`ID_NAV_SERVICE_TOKEN`, provisioned per version by the release
  workflow from the Secrets Door). Unset or mismatched fails closed.

## The oracle

For a fixed snapshot, this Worker's answers must equal the Rust
executor's answers over the same snapshot — byte-for-byte, cursors
included. The shared fixtures in `test/fixtures/` are generated and
verified by `crates/id-core/tests/nav_fixture_parity.rs`
(`NAV_FIXTURE_GEN=1` regenerates after an intentional executor
change) and replayed by `test/parity.test.ts`.

## Operations

- `GET /version` → `{service, version}` (the release health gate
  reads the deployed commit SHA from `version`).
- `GET /healthz` → `{ok: true}`.
- Responses carry `x-id-nav-snapshot: <exported_at>`; a republished
  snapshot changes answers and stamp on the next request (the Worker
  re-reads the object whenever its etag moves).
- No snapshot, or one that does not parse or build: `503`, never a
  guessed answer.

Releases run through `.github/workflows/id-nav-auto-release.yml`
(shared `cf-worker-version-release.sh` machinery, exact-SHA gate,
rollback by version id; `release-version.mjs` checks the uploaded
version's bindings before promotion).
