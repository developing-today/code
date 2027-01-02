# ID Docs-vs-Code Drift Audit: Slice 41 (`reference/roc-app-conventions.md`, `reference/roc-shared-helpers.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 2; re-audited in `b240`, `b252`, `b261`, `b267`)
- **Base SHA:** `4caf817e065b23bae160be20fdae40826f001c29` (initial snapshot `2f1c6bd2a66799d168d8d6f165e7df421cc52077`)
- **Re-audited (UTC):** `2027-01-02T05:27:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited docs:**
  - [`pkgs/id/book/reference/roc-app-conventions.md`](../../../pkgs/id/book/reference/roc-app-conventions.md)
  - [`pkgs/id/book/reference/roc-shared-helpers.md`](../../../pkgs/id/book/reference/roc-shared-helpers.md)
- **Summary:** 9 claims checked -- 8 holds, 1 drifted, 0 unverifiable.

> **Status update (`4caf817e06`, 2027-01-02T05:27:00Z):** Re-audited statically against `4caf817e065b23bae160be20fdae40826f001c29` (`compiled_by_producer: false`). Claim `#1` remains **drifted**: `pkgs/id/book/reference/roc-app-conventions.md:3` cites `pkgs/id/apps/*/ (the 387 packaged apps)`, lagging the live count of **393** immediate-child `pkgs/id/apps/*/app.toml` manifests by 6 apps. Live tallies: **8 holds | 1 drifted | 0 unverifiable**.

## Claim Table

| #   | Source doc                         | Claimed behavior / count                                                                                                        | Code / artifact evidence at base SHA                                                                            | Verdict |
| --- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `reference/roc-app-conventions.md` | Source header cites `pkgs/id/apps/*/ (the 387 packaged apps)` (`line 3`)                                                        | Still drifted at `4caf817e06`: `HEAD` contains **393** immediate-child `pkgs/id/apps/*/app.toml` files (lag -6) | DRIFT   |
| 2   | `reference/roc-app-conventions.md` | Shared kit packages `pkgs/id/packages/id-app-kit/`, `id-midway-kit/`, `id-utility-kit/` and `pkgs/id/scripts/roc-check-apps.sh` | All 3 package directories and `roc-check-apps.sh` exist at the documented paths                                 | HOLDS   |
| 3   | `reference/roc-app-conventions.md` | `scripts/roc-kit.py new <dir>` supports `--template` choices `editor`, `live`, `game`, `tool`, `board`, `table`                 | All 6 template names are defined in `pkgs/id/scripts/roc-kit.py`                                                | HOLDS   |
| 4   | `reference/roc-app-conventions.md` | Host-shape and midway build scripts `scripts/roc_app_host_shape.py` and `scripts/build-midway.sh`                               | Both exist under `pkgs/id/scripts/`                                                                             | HOLDS   |
| 5   | `reference/roc-shared-helpers.md`  | Helper guard and census scripts `scripts/roc_shared_helper_guard.py` and `scripts/roc_helper_census.py`                         | Both exist under `pkgs/id/scripts/`                                                                             | HOLDS   |
| 6   | `reference/roc-shared-helpers.md`  | `scripts/roc_shared_helper_guard.py` runs in `roc-test.sh`                                                                      | `pkgs/id/scripts/roc-test.sh` explicitly invokes `roc_shared_helper_guard.py`                                   | HOLDS   |
| 7   | `reference/roc-shared-helpers.md`  | `lib` alias (`examples/roc-world/package.roc`) exposes `RocText`, `RocList`, `RocNum`, `RocApart`, and `RocJson`                | All 5 modules are exported in `pkgs/id/examples/roc-world/package.roc`                                          | HOLDS   |
| 8   | `reference/roc-shared-helpers.md`  | References `crates/id-core/src/idbundle_v2.rs`                                                                                  | File exists at `pkgs/id/crates/id-core/src/idbundle_v2.rs`                                                      | HOLDS   |
| 9   | `reference/roc-shared-helpers.md`  | Shared package governance docs alongside `pkgs/id/packages/`                                                                    | `pkgs/id/packages/CONFORMANCE.md` and `pkgs/id/packages/README.md` exist                                        | HOLDS   |

## Drifts to Follow Up

1. **`pkgs/id/book/reference/roc-app-conventions.md:3` stale packaged-app count (`387` vs `393`):** Update `(the 387 packaged apps)` to `(the 393 packaged apps)` to match immediate-child `pkgs/id/apps/*/app.toml` manifests.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md)
