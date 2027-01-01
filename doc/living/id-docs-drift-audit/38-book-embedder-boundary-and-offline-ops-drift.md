# ID Docs Drift Audit -- Slice 38: Book Chapters `embedder-boundary.md`, `date-handoff.md`, and `offline-transit.md`

- **Snapshot commit**: `c100a58ecdd6b59f3b6eacece4d5a3f94e9a7427` (prior snapshot `b83e5531c52b57d605c78492153867ec1f39ef96`)
- **Generated (UTC)**: `2027-01-01T20:33:00Z` (prior `2027-01-01T10:17:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/book/library/embedder-boundary.md:1-58`
  - `pkgs/id/book/operations/date-handoff.md:1-80`
  - `pkgs/id/book/operations/offline-transit.md:1-46`
- **Claims extracted**: `9`
- **Verdicts**: `9` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID      | Doc `file:line`                                       | Claim Summary                                                                                                                                                                                          | Code Evidence (`file:line`)                                                                                                                                                                     | Verdict   | Disposition |
| ------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ----------- |
| `EO-01` | `pkgs/id/book/library/embedder-boundary.md:5`         | The `id` facade declares `42` modules of its own code and `95` `pub use id_*` sub-crate re-export statements.                                                                                          | `pkgs/id/src/lib.rs` contains `42` top-level `pub mod` declarations and `95` `^pub use id_*` statements (`91` single-line including `pub use id_web as web;` + `4` multi-line `id_cli` blocks). | **holds** | None        |
| `EO-02` | `pkgs/id/book/library/embedder-boundary.md:3,13-22`   | Consumer fixture `pkgs/id/tests/embedder_boundary.rs` exercises `GraphStore::open`, `GraphStore::open_read_only`, `syntax::parse`, `portable_graph::query::query`, `reference_pack`, and `MAGIC_V2`.   | `pkgs/id/tests/embedder_boundary.rs` exists and invokes all 6 named symbols directly against the `id` crate surface.                                                                            | **holds** | None        |
| `EO-03` | `pkgs/id/book/library/embedder-boundary.md:58`        | The `#2031` first-app PoC landed in `pkgs/id/tests/first_app_poc.rs`.                                                                                                                                  | `pkgs/id/tests/first_app_poc.rs` exists in the repository.                                                                                                                                      | **holds** | None        |
| `EO-04` | `pkgs/id/book/operations/date-handoff.md:21-22`       | Rehearsal script paths `pkgs/id/apps/meeting-planner/planner.py` and `pkgs/id/contract/examples/calendar-date-selection.v1.json` exist.                                                                | Both files exist at exact paths in the repository.                                                                                                                                              | **holds** | None        |
| `EO-05` | `pkgs/id/book/operations/date-handoff.md:17,61`       | Fixture date is March 8, 2026 (`2026-03-08`) and expires on March 8, 2030 (`2030-03-08T18:00:00Z`).                                                                                                    | `pkgs/id/contract/examples/calendar-date-selection.v1.json` carries `selection.date = "2026-03-08"` and top-level `"expires_at": "2030-03-08T18:00:00Z"`.                                                          | **holds** | None        |
| `EO-06` | `pkgs/id/book/operations/date-handoff.md:27-75`       | `planner.py` implements subcommands `review`, `portable`, `draft`, `serve`, and `prune-expired`, flags `--date-destinations`, `--issue`, `--revoke`, `--apply`, and default local server port `18691`. | `pkgs/id/apps/meeting-planner/planner.py` defines all 5 subcommands, all 4 flags, and port `18691`.                                                                                             | **holds** | None        |
| `EO-07` | `pkgs/id/book/operations/offline-transit.md:18`       | Example binary `gtfs_stop_board` lives in crate `id-core` (`cargo build --locked -p id-core --example gtfs_stop_board`).                                                                               | `pkgs/id/crates/id-core/examples/gtfs_stop_board.rs` exists in `id-core`.                                                                                                                       | **holds** | None        |
| `EO-08` | `pkgs/id/book/operations/offline-transit.md:20-28,32` | `gtfs_stop_board` accepts `--find-stop`, `--create-favorite`, `--favorite`, `--html`, `--output`, and `--as-of`.                                                                                       | `pkgs/id/crates/id-core/examples/gtfs_stop_board.rs` parses all 6 documented flags.                                                                                                             | **holds** | None        |
| `EO-09` | `pkgs/id/book/operations/offline-transit.md:12-16`    | Synthetic GTFS fixture files (`stops.txt`, `calendar.txt`, `calendar_dates.txt`, `trips.txt`, `stop_times.txt`) use extended GTFS `25:10:00` time syntax supported by the bounded schedule reader.     | `pkgs/id/crates/id-core/examples/gtfs_stop_board.rs` reads these exact 5 GTFS files via `id_core::gtfs_schedule`.                                                                               | **holds** | None        |

## Re-runnable Verification Method

- `cargo test -p id --test embedder_boundary`
- `cargo build --locked -p id-core --example gtfs_stop_board`
- `python3 pkgs/id/apps/meeting-planner/planner.py --help`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`

## Current-main verification and living-spec pointers

Verified at `c100a58ecdd6b59f3b6eacece4d5a3f94e9a7427` (2027-01-01T20:33:00Z, `compiled_by_producer: false` / `statically_audited_only`; all `EO-01`–`EO-09` anchors confirmed unchanged):

- **`EO-01` reconciled (`95` `pub use id_*` statements)**: [`pkgs/id/book/library/embedder-boundary.md`](../../../pkgs/id/book/library/embedder-boundary.md) line `5` and [`pkgs/id/src/lib.rs`](../../../pkgs/id/src/lib.rs) both carry `42` top-level `pub mod` declarations and **95** `^pub use id_*` re-export statements (`91` single-line including `pub use id_web as web;` plus `4` multi-line `id_cli` re-export blocks), superseding the earlier `94` `pub use id_*::` count from `b27a9e01dd`.
- **Holding boundary & offline-ops artifacts**: [`pkgs/id/tests/embedder_boundary.rs`](../../../pkgs/id/tests/embedder_boundary.rs), [`pkgs/id/tests/first_app_poc.rs`](../../../pkgs/id/tests/first_app_poc.rs), [`pkgs/id/apps/meeting-planner/planner.py`](../../../pkgs/id/apps/meeting-planner/planner.py), [`pkgs/id/contract/examples/calendar-date-selection.v1.json`](../../../pkgs/id/contract/examples/calendar-date-selection.v1.json), and [`pkgs/id/crates/id-core/examples/gtfs_stop_board.rs`](../../../pkgs/id/crates/id-core/examples/gtfs_stop_board.rs) all hold (`9` holds | `0` drifted | `0` unverifiable).
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).
