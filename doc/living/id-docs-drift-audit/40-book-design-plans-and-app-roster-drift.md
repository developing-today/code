# ID Docs-vs-Code Drift Audit: Slice 40 (`design/platform-performance-class.md`, `plans/flagship-apps-and-games.md`, `reference/app-roster.md`)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b13` (Series 1; re-audited in `b240`, `b252`, `b261`)
- **Base SHA:** `76e6c63ec80b1278a8766e40a86570f9734e2c01` (initial snapshot `2f1c6bd2a66799d168d8d6f165e7df421cc52077`)
- **Re-audited (UTC):** `2027-01-01T21:22:00Z` (`compiled_by_producer: false`, statically audited only)
- **Audited docs:**
  - [`pkgs/id/book/design/platform-performance-class.md`](../../../pkgs/id/book/design/platform-performance-class.md)
  - [`pkgs/id/book/plans/flagship-apps-and-games.md`](../../../pkgs/id/book/plans/flagship-apps-and-games.md)
  - [`pkgs/id/book/reference/app-roster.md`](../../../pkgs/id/book/reference/app-roster.md)
- **Summary:** 9 claims checked -- 7 holds, 2 drifted, 0 unverifiable.

> **Status update (`76e6c63ec8`, 2027-01-01T21:22:00Z):** Re-audited statically against `76e6c63ec80b1278a8766e40a86570f9734e2c01` (`compiled_by_producer: false`). Live immediate-child `pkgs/id/apps/*/app.toml` manifests have grown to **393** (and `pkgs/id-explorer/src/packaged.json` to **394** entries). `pkgs/id/book/reference/app-roster.md` holds at **393** manifests / 393 table rows (Claim `#4`), whereas `pkgs/id/book/plans/flagship-apps-and-games.md` lines `5`, `9`, `13`, and `14` **re-drifted** at **387** manifests (`385` `.roc` + `2` non-Roc) and **388** Packaged Store entries (Claims `#5` and `#6`, lagging by 6 apps). Live tallies: **7 holds | 2 drifted | 0 unverifiable**.

## Claim Table

| #   | Source doc                             | Claimed behavior / count                                                                                                                              | Code / artifact evidence at base SHA                                                                                         | Verdict |
| --- | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------- |
| 1   | `design/platform-performance-class.md` | Domain `id.platform-performance-evidence.v1`, `PerformanceBudgetStatus` (`Unknown`, `MeetsBudget`, `BelowBudget`, `Refused`), and `update_throughput` | All symbols and domain literal present in `pkgs/id/crates/id-caps/src/platform_performance.rs`                               | HOLDS   |
| 2   | `design/platform-performance-class.md` | Reference fixture `entity-iteration-query` models velocity-read / position-write iteration                                                            | Present in `pkgs/id/crates/id-caps/src/platform_performance_fixture.rs`                                                      | HOLDS   |
| 3   | `design/platform-performance-class.md` | Retained measured-profile evidence JSON files `fleet-actions-linux-x86_64.json` and `fleet-laptop-amd-ryzen-7-7840u.json`                             | Both files exist under `pkgs/id/book/design/platform-performance-evidence/` (2,909 B and 2,907 B)                            | HOLDS   |
| 4   | `reference/app-roster.md`              | `Tracked app manifests: 393` with 393 table rows matching immediate-child `pkgs/id/apps/*/app.toml`                                                   | `git ls-tree` confirms exactly **393** immediate-child `pkgs/id/apps/*/app.toml` files; table has **393** rows               | HOLDS   |
| 5   | `plans/flagship-apps-and-games.md`     | Summarizes "387-app `pkgs/id/apps/` roster" and "387 valid `app.toml` manifests" (`lines 5, 9, 13`)                                                   | Re-drifted at `76e6c63ec8`: `git ls-tree` confirms **393** immediate-child `pkgs/id/apps/*/app.toml` manifests (lag -6)      | DRIFT   |
| 6   | `plans/flagship-apps-and-games.md`     | "388" Packaged Store entries indexed in `pkgs/id-explorer/src/packaged.json` (`line 14`)                                                              | Re-drifted at `76e6c63ec8`: `pkgs/id-explorer/src/packaged.json` contains **394** entries (393 apps + tutorial `notes-wall`) | DRIFT   |
| 7   | `plans/flagship-apps-and-games.md`     | Store category separation verified by `pkgs/id-explorer/test/store-categories.test.mjs`                                                               | File exists at `pkgs/id-explorer/test/store-categories.test.mjs`                                                             | HOLDS   |
| 8   | `plans/flagship-apps-and-games.md`     | Launchpad game engine adapters `player/club/board-engine.mjs`, `player/board-bot.mjs`, `player/boards.mjs`, `player/club/rhythm.mjs`                  | All 4 adapter modules exist under `pkgs/id-explorer/`                                                                        | HOLDS   |
| 9   | `plans/flagship-apps-and-games.md`     | Roster and catalog scripts `pkgs/id/scripts/app_roster.py` and `pkgs/id-explorer/catalog.py`                                                          | Both scripts exist at the documented paths                                                                                   | HOLDS   |

## Drifts to Follow Up

1. **`pkgs/id/book/plans/flagship-apps-and-games.md:5,9,13,14` re-drifted counts (`387`/`388` vs `393`/`394`):** Update roster census from `387` manifests (`385` `.roc` + `atlas-notes` and `meeting-planner`) / `388` Packaged Store entries to **393** manifests (`391` `.roc` + `2` non-Roc) / **394** Packaged Store entries.

## Related Living Specifications

- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md)
