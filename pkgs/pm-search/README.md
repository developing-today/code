# pm-search (#30595)

The PM app's unified search: one query over **Atlas** and the fleet's
other sources, grouped by source. Drew's order, 2026-12-24; design
record in
[`doc/2026-12-24T17-33-20Z_design_pm-unified-search/`](../../doc/2026-12-24T17-33-20Z_design_pm-unified-search/2026-12-24T17-33-20Z_design_pm-unified-search.md).

## Pieces

- **`worker/`** — `pm-search-door`, the backend door. The APK holds
  no fleet credentials; the Worker fans out with its own per-source
  credentials (Worker secrets, installed by vault name) to:
  - **Atlas (live)** — Atlas's own data in its Turso embedded
    servers, searched through the hosted `atlas-search` Worker
    (service binding; gate token secret),
  - **Atlas Ledger** — the ops ledger (quota registry, subscription
    tracker, ports registry, idea register, runbooks) via Cloudflare
    AI Search `ask-the-ledger` over the `atlas-ledger-snapshots`
    index (authenticated CF API; the indexed snapshot is dated
    **2026-11-05** — publisher revival in flight — and every Ledger
    group is stamped with that date). A distinct corpus from Atlas
    (live), not a copy of it,
  - **Drive** — the patch-exchange roots via the `drive-door` Worker
    (service binding; name match over cached listings),
  - **GitHub** — issue + code search over `developing-today/code`.
    The ID graph and fleet queue have no HTTP search surface yet; the
    backend returns them as explicit `not_wired` groups.
- **`android/`** — the PM Android app (package `today.developing.pm`).
  One search screen; grouped results with source labels; URL results
  open in the browser, Atlas chunks expand in place. Build and
  release follow the ID Launchpad's patterns — see
  [`android/RELEASE.md`](android/RELEASE.md).

## Release

Worker source changes under `worker/` use
`.github/workflows/pm-search-door-deploy.yml` and the shared staged versions
gate. The gate checks `/health` and requires `/version` to report the exact
source commit before promotion; it records the deployed commit in
`pm-stack/platform/workers.json`.

Separately, a tag `pm/vX.Y.Z` (fleet grammar) →
`.github/workflows/pm-search-release.yml` builds, signs, verifies, and
publishes the GitHub release with `PM-<version>.apk`, `SHA256SUMS`, and
`latest.json`.

## Schedule & CI registry alignment

Cross-reference with [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 7, `#30686`):

- **Worker cron trigger (`worker/wrangler.toml` `[triggers]`):** `*/10 * * * *` (every 10 minutes UTC) invokes `scheduled` in `worker/src/worker.js` to rebuild the Drive root-listings snapshot in KV (`DRIVE_LISTINGS_KV`) from `drive-door`.
- **Release workflow (not scheduled):** `.github/workflows/pm-search-release.yml` runs on `pm/vX.Y.Z` tags.
- **Nightly CI tests (Surface 4):** `.github/workflows/pm-stack-tests.yml` runs daily at 07:17 UTC (`17 7 * * *`) and on `workflow_dispatch` (5–20 minute per-job timeout; no `push` or `pull_request` triggers).
