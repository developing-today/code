# ID Docs-vs-Code Drift Audit: Slice 40 (`design/platform-performance-class.md`, `plans/flagship-apps-and-games.md`, `reference/app-roster.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 1)
- **Base SHA:** `2f1c6bd2a66799d168d8d6f165e7df421cc52077`
- **Audited docs:**
  - `pkgs/id/book/design/platform-performance-class.md`
  - `pkgs/id/book/plans/flagship-apps-and-games.md`
  - `pkgs/id/book/reference/app-roster.md`
- **Summary:** 9 claims checked -- 7 holds, 2 drifted, 0 unverifiable.

## Claim Table

| #   | Source doc                             | Claimed behavior / count                                                                                                                              | Code / artifact evidence at base SHA                                                                             | Verdict |
| --- | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `design/platform-performance-class.md` | Domain `id.platform-performance-evidence.v1`, `PerformanceBudgetStatus` (`Unknown`, `MeetsBudget`, `BelowBudget`, `Refused`), and `update_throughput` | All symbols and domain literal present in `pkgs/id/crates/id-caps/src/platform_performance.rs`                   | HOLDS   |
| 2   | `design/platform-performance-class.md` | Reference fixture `entity-iteration-query` models velocity-read / position-write iteration                                                            | Present in `pkgs/id/crates/id-caps/src/platform_performance_fixture.rs`                                          | HOLDS   |
| 3   | `design/platform-performance-class.md` | Retained measured-profile evidence JSON files `fleet-actions-linux-x86_64.json` and `fleet-laptop-amd-ryzen-7-7840u.json`                             | Both files exist under `pkgs/id/book/design/platform-performance-evidence/` (2,909 B and 2,907 B)                | HOLDS   |
| 4   | `reference/app-roster.md`              | `Tracked app manifests: 382` with 382 table rows matching immediate-child `pkgs/id/apps/*/app.toml`                                                   | `git ls-tree` confirms exactly 382 immediate-child `pkgs/id/apps/*/app.toml` files; table has 382 rows           | HOLDS   |
| 5   | `plans/flagship-apps-and-games.md`     | Summarizes "379-app `pkgs/id/apps/` roster" and "379 valid `app.toml` manifests"                                                                      | `HEAD` contains **382** immediate-child `pkgs/id/apps/*/app.toml` manifests (matching `reference/app-roster.md`) | DRIFT   |
| 6   | `plans/flagship-apps-and-games.md`     | "380" Packaged Store entries indexed in `pkgs/id-explorer/src/packaged.json`                                                                          | `pkgs/id-explorer/src/packaged.json` currently contains **383** entries (382 apps + tutorial `notes-wall`)       | DRIFT   |
| 7   | `plans/flagship-apps-and-games.md`     | Store category separation verified by `pkgs/id-explorer/test/store-categories.test.mjs`                                                               | File exists at `pkgs/id-explorer/test/store-categories.test.mjs`                                                 | HOLDS   |
| 8   | `plans/flagship-apps-and-games.md`     | Launchpad game engine adapters `player/club/board-engine.mjs`, `player/board-bot.mjs`, `player/boards.mjs`, `player/club/rhythm.mjs`                  | All 4 adapter modules exist under `pkgs/id-explorer/`                                                            | HOLDS   |
| 9   | `plans/flagship-apps-and-games.md`     | Roster and catalog scripts `pkgs/id/scripts/app_roster.py` and `pkgs/id-explorer/catalog.py`                                                          | Both scripts exist at the documented paths                                                                       | HOLDS   |

## Drifts to Follow Up

1. **`plans/flagship-apps-and-games.md` stale roster count (379 vs 382):** Update the prose and census table from 379 to 382 tracked `app.toml` manifests (380 `.roc` apps + `atlas-notes` and `meeting-planner`, or re-run `app_roster.py --check` to refresh the exact Roc/non-Roc split).
2. **`plans/flagship-apps-and-games.md` stale `packaged.json` count (380 vs 383):** Update the Packaged Store entries row from 380 to 383 to match `pkgs/id-explorer/src/packaged.json`.
