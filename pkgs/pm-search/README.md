# pm-search (#30595)

The PM app's unified search: one query over **Atlas** and the fleet's
other sources, grouped by source. Drew's order, 2026-12-24; design
record in
[`doc/2026-12-24T17-33-20Z_design_pm-unified-search/`](../../doc/2026-12-24T17-33-20Z_design_pm-unified-search/2026-12-24T17-33-20Z_design_pm-unified-search.md).

## Pieces

- **`worker/`** — `pm-search-door`, the backend door. The APK holds
  no fleet credentials; the Worker fans out with its own per-source
  credentials (Worker secrets, installed by vault name) to:
  - **Atlas** — Cloudflare AI Search `ask-the-ledger` over the whole
    `atlas-ledger-snapshots` index (authenticated CF API; the indexed
    snapshot is dated **2026-11-05** and every Atlas group is stamped
    with that date),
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

Tag `pm/vX.Y.Z` (fleet grammar) → `.github/workflows/pm-search-release.yml`
builds, signs, verifies, and publishes the GitHub release with
`PM-<version>.apk`, `SHA256SUMS`, and `latest.json`.
