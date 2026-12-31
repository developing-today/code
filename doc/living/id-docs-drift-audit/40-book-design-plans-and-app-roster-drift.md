# ID Docs-vs-Code Drift Audit: Slice 40 (`design/platform-performance-class.md`, `plans/flagship-apps-and-games.md`, `reference/app-roster.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 1; re-audited in `b225`)
- **Base SHA:** `d96db5b60a197921e8e722c3464d4a0de08b312d` (initial snapshot `2f1c6bd2a66799d168d8d6f165e7df421cc52077`)
- **Re-audited (UTC):** `2026-12-31T07:40:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited docs:**
  - [`pkgs/id/book/design/platform-performance-class.md`](../../../pkgs/id/book/design/platform-performance-class.md)
  - [`pkgs/id/book/plans/flagship-apps-and-games.md`](../../../pkgs/id/book/plans/flagship-apps-and-games.md)
  - [`pkgs/id/book/reference/app-roster.md`](../../../pkgs/id/book/reference/app-roster.md)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

> **Status update (`d96db5b60a`, 2026-12-31 UTC):** Re-audited statically against `d96db5b60a197921e8e722c3464d4a0de08b312d` (`compiled_by_producer: false`). Both prior drifts (Claims `#5` and `#6`) are now **resolved**: `pkgs/id/book/plans/flagship-apps-and-games.md` lines 5, 9, 13, and 14 now report **382** `app.toml` manifests (380 `.roc` apps plus `atlas-notes` and `meeting-planner`) and **383** Packaged Store entries in `pkgs/id-explorer/src/packaged.json`, matching live repository counts.

## Claim Table

| #   | Source doc                             | Claimed behavior / count                                                                                                                              | Code / artifact evidence at base SHA                                                                                      | Verdict |
| --- | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `design/platform-performance-class.md` | Domain `id.platform-performance-evidence.v1`, `PerformanceBudgetStatus` (`Unknown`, `MeetsBudget`, `BelowBudget`, `Refused`), and `update_throughput` | All symbols and domain literal present in `pkgs/id/crates/id-caps/src/platform_performance.rs`                            | HOLDS   |
| 2   | `design/platform-performance-class.md` | Reference fixture `entity-iteration-query` models velocity-read / position-write iteration                                                            | Present in `pkgs/id/crates/id-caps/src/platform_performance_fixture.rs`                                                   | HOLDS   |
| 3   | `design/platform-performance-class.md` | Retained measured-profile evidence JSON files `fleet-actions-linux-x86_64.json` and `fleet-laptop-amd-ryzen-7-7840u.json`                             | Both files exist under `pkgs/id/book/design/platform-performance-evidence/` (2,909 B and 2,907 B)                         | HOLDS   |
| 4   | `reference/app-roster.md`              | `Tracked app manifests: 382` with 382 table rows matching immediate-child `pkgs/id/apps/*/app.toml`                                                   | `git ls-tree` confirms exactly 382 immediate-child `pkgs/id/apps/*/app.toml` files; table has 382 rows                    | HOLDS   |
| 5   | `plans/flagship-apps-and-games.md`     | Summarizes "382-app `pkgs/id/apps/` roster" and "382 valid `app.toml` manifests" (`lines 5, 9, 13`)                                                   | Resolved at `d96db5b60a`: `git ls-tree` confirms **382** immediate-child `pkgs/id/apps/*/app.toml` manifests              | HOLDS   |
| 6   | `plans/flagship-apps-and-games.md`     | "383" Packaged Store entries indexed in `pkgs/id-explorer/src/packaged.json` (`line 14`)                                                              | Resolved at `d96db5b60a`: `pkgs/id-explorer/src/packaged.json` contains **383** entries (382 apps + tutorial `notes-wall`) | HOLDS   |
| 7   | `plans/flagship-apps-and-games.md`     | Store category separation verified by `pkgs/id-explorer/test/store-categories.test.mjs`                                                               | File exists at `pkgs/id-explorer/test/store-categories.test.mjs`                                                          | HOLDS   |
| 8   | `plans/flagship-apps-and-games.md`     | Launchpad game engine adapters `player/club/board-engine.mjs`, `player/board-bot.mjs`, `player/boards.mjs`, `player/club/rhythm.mjs`                  | All 4 adapter modules exist under `pkgs/id-explorer/`                                                                     | HOLDS   |
| 9   | `plans/flagship-apps-and-games.md`     | Roster and catalog scripts `pkgs/id/scripts/app_roster.py` and `pkgs/id-explorer/catalog.py`                                                          | Both scripts exist at the documented paths                                                                                | HOLDS   |

## Drifts to Follow Up

None remaining at `d96db5b60a197921e8e722c3464d4a0de08b312d` (Claims `#5` and `#6` reconciled).

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
