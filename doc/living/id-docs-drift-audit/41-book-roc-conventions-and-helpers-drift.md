# ID Docs-vs-Code Drift Audit: Slice 41 (`reference/roc-app-conventions.md`, `reference/roc-shared-helpers.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 2; re-audited in `b225`)
- **Base SHA:** `d96db5b60a197921e8e722c3464d4a0de08b312d` (initial snapshot `2f1c6bd2a66799d168d8d6f165e7df421cc52077`)
- **Re-audited (UTC):** `2026-12-31T07:40:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited docs:**
  - [`pkgs/id/book/reference/roc-app-conventions.md`](../../../pkgs/id/book/reference/roc-app-conventions.md)
  - [`pkgs/id/book/reference/roc-shared-helpers.md`](../../../pkgs/id/book/reference/roc-shared-helpers.md)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`d96db5b60a`, 2026-12-31 UTC):** Re-audited statically against `d96db5b60a197921e8e722c3464d4a0de08b312d` (`compiled_by_producer: false`). Claim `#1` is now **resolved**: `pkgs/id/book/reference/roc-app-conventions.md:3` now cites `pkgs/id/apps/*/ (the 382 packaged apps)`, matching the 382 immediate-child `pkgs/id/apps/*/app.toml` manifests in the tree.

## Claim Table

| #   | Source doc                         | Claimed behavior / count                                                                                                        | Code / artifact evidence at base SHA                                                               | Verdict |
| --- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ------- |
| 1   | `reference/roc-app-conventions.md` | Source header cites `pkgs/id/apps/*/ (the 382 packaged apps)` (`line 3`)                                                        | Resolved at `d96db5b60a`: `HEAD` contains **382** immediate-child `pkgs/id/apps/*/app.toml` files  | HOLDS   |
| 2   | `reference/roc-app-conventions.md` | Shared kit packages `pkgs/id/packages/id-app-kit/`, `id-midway-kit/`, `id-utility-kit/` and `pkgs/id/scripts/roc-check-apps.sh` | All 3 package directories and `roc-check-apps.sh` exist at the documented paths                    | HOLDS   |
| 3   | `reference/roc-app-conventions.md` | `scripts/roc-kit.py new <dir>` supports `--template` choices `editor`, `live`, `game`, `tool`, `board`, `table`                 | All 6 template names are defined in `pkgs/id/scripts/roc-kit.py`                                   | HOLDS   |
| 4   | `reference/roc-app-conventions.md` | Host-shape and midway build scripts `scripts/roc_app_host_shape.py` and `scripts/build-midway.sh`                               | Both exist under `pkgs/id/scripts/`                                                                | HOLDS   |
| 5   | `reference/roc-shared-helpers.md`  | Helper guard and census scripts `scripts/roc_shared_helper_guard.py` and `scripts/roc_helper_census.py`                         | Both exist under `pkgs/id/scripts/`                                                                | HOLDS   |
| 6   | `reference/roc-shared-helpers.md`  | `scripts/roc_shared_helper_guard.py` runs in `roc-test.sh`                                                                      | `pkgs/id/scripts/roc-test.sh` explicitly invokes `roc_shared_helper_guard.py`                      | HOLDS   |
| 7   | `reference/roc-shared-helpers.md`  | `lib` alias (`examples/roc-world/package.roc`) exposes `RocText`, `RocList`, `RocNum`, `RocApart`, and `RocJson`                | All 5 modules are exported in `pkgs/id/examples/roc-world/package.roc`                             | HOLDS   |
| 8   | `reference/roc-shared-helpers.md`  | References `crates/id-core/src/idbundle_v2.rs`                                                                                  | File exists at `pkgs/id/crates/id-core/src/idbundle_v2.rs`                                         | HOLDS   |
| 9   | `reference/roc-shared-helpers.md`  | Shared package governance docs alongside `pkgs/id/packages/`                                                                    | `pkgs/id/packages/CONFORMANCE.md` and `pkgs/id/packages/README.md` exist                           | HOLDS   |

## Drifts to Follow Up

None remaining at `d96db5b60a197921e8e722c3464d4a0de08b312d` (Claim `#1` reconciled).

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
