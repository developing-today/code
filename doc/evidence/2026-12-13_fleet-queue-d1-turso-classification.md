# Fleet queue D1/Turso schema classification — 2026-12-13

This receipt classifies the table inventory in the read-only count snapshot [`2026-12-13_fleet-queue-d1-turso-counts.json`](2026-12-13_fleet-queue-d1-turso-counts.json) against the checked-in schema owners. It is an inventory classification, **not** a reconciliation, migration, or cutover authorization.

## Method and source scope

The snapshot timestamp is `2026-12-13T02:33:01.681298Z`. Table names and counts came from `scripts/fleet/queue_state_parity.py`, which queries SQLite's table catalog and uses `SELECT COUNT(*)`; it does not read row contents. This review matched names to the checked-in schema/DDL owners at source revision `8dd762d090c222821ac9a187d4a0fd8b6949acae`; the count snapshot itself was produced from earlier source revision `cff1660aa2353a51a8bbb58c2fcfe4edaf951f40` (see PR #24655).

Schema families used below:

- **queue-core** — `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs` (native queue DDL); the hosted D1 implementation is `pkgs/fleet/hosted-worker/src/d1-queue-store.ts`.
- **queue-placement** — `pkgs/fleet/crates/fleet-queue/src/turso_queue/placement_coord.rs` and `placement.rs`; placement sessions also have queue-store DDL in `core.rs`.
- **queue-extensions** — `actions_exec.rs`, `merge_intent.rs`, and queue-store support in `pkgs/fleet/hosted-worker/src/`.
- **queue-mirror/telemetry** — `pkgs/fleet/fleet-fetch.py` owns `agent_repo_snapshots`/`agent_watermarks`; GitHub mirror tables are a separate read model (see `pkgs/fleet/hosted-worker/test/libsql-queue-parity.test.ts`). `agent_events_pg_history` is historical telemetry, not a queue task table.
- **decisions-store** — `pkgs/fleet/hosted-worker/src/d1-decisions-store.ts`; these adjacent D1 application tables are not fleet-queue task state.
- **queue-backup metadata** — `_fleet_queue_backup_meta` is the live-D1 backup export record described by `infra/fleet-queue-backup/README.md` and `docs/RUNBOOK.md`; it is not task/lease state. The count snapshot alone does not establish whether its timestamp is current.

A family label establishes the checked-in code's table purpose/owner only. It does not establish when or by which operation a particular live database row was created. **Count-delta cause remains unresolved** for all unequal counts and for all D1-only tables: the catalog/count snapshot cannot distinguish legitimate post-snapshot writes, retention, migration timing, stale rows, or incomplete copying. Equal counts are not row-level parity.

## Per-table classification

`D1/Turso` shows the observed counts. The signed delta is D1 minus Turso; `—` means there was no same-named Turso table in the inventory, not a zero-row table.

| Table                         |          D1/Turso | Delta and observed status | Schema family          |
| ----------------------------- | ----------------: | ------------------------- | ---------------------- |
| `_fleet_queue_backup_meta`    |             1 / — | D1-only                   | queue-backup metadata  |
| `actions_exec_commands`       |          756 / 49 | +707 (D1-ahead)           | queue-extensions       |
| `actions_exec_io`             |        1,191 / 48 | +1,143 (D1-ahead)         | queue-extensions       |
| `actions_exec_sessions`       |          622 / 49 | +573 (D1-ahead)           | queue-extensions       |
| `agent_events_pg_history`     | 203,004 / 203,004 | 0 (equal)                 | queue-mirror/telemetry |
| `agent_repo_snapshots`        |             4 / 4 | 0 (equal)                 | queue-mirror/telemetry |
| `agent_watermarks`            |            10 / 6 | +4 (D1-ahead)             | queue-mirror/telemetry |
| `checkpoints`                 |   15,124 / 11,209 | +3,915 (D1-ahead)         | queue-core             |
| `creation_outbox`             |             8 / 8 | 0 (equal)                 | queue-core             |
| `creation_outbox_circuit`     |             1 / 1 | 0 (equal)                 | queue-core             |
| `creation_outbox_control`     |             0 / 0 | 0 (equal)                 | queue-core             |
| `creation_outbox_events`      |             0 / 0 | 0 (equal)                 | queue-core             |
| `decisions_drafts`            |            15 / — | D1-only                   | decisions-store        |
| `decisions_events`            |           476 / — | D1-only                   | decisions-store        |
| `decisions_sets`              |           178 / — | D1-only                   | decisions-store        |
| `events`                      | 508,752 / 431,185 | +77,567 (D1-ahead)        | queue-core             |
| `github_issue_history`        |    66,189 / 1,834 | +64,355 (D1-ahead)        | queue-mirror/telemetry |
| `github_label_history`        |      22,499 / 860 | +21,639 (D1-ahead)        | queue-mirror/telemetry |
| `github_mirror_deleted_notes` |             3 / 0 | +3 (D1-ahead)             | queue-mirror/telemetry |
| `github_mirror_issues`        |    13,005 / 9,519 | +3,486 (D1-ahead)         | queue-mirror/telemetry |
| `github_mirror_meta`          |             4 / 4 | 0 (equal)                 | queue-mirror/telemetry |
| `github_mirror_pull_requests` |   17,572 / 10,904 | +6,668 (D1-ahead)         | queue-mirror/telemetry |
| `github_mirror_tombstones`    |             0 / 0 | 0 (equal)                 | queue-mirror/telemetry |
| `lanes`                       |         349 / 263 | +86 (D1-ahead)            | queue-core             |
| `leases`                      |           19 / 50 | -31 (Turso-ahead)         | queue-core             |
| `merge_intents`               |             5 / 3 | +2 (D1-ahead)             | queue-extensions       |
| `origination_mappings`        |             0 / — | D1-only                   | queue-core             |
| `placement_budgets`           |             1 / — | D1-only                   | queue-placement        |
| `placement_claims`            |         4,109 / — | D1-only                   | queue-placement        |
| `placement_owner_state`       |             3 / — | D1-only                   | queue-placement        |
| `placement_sessions`          |     8,555 / 1,404 | +7,151 (D1-ahead)         | queue-placement        |
| `queue_links`                 |        36,840 / — | D1-only                   | queue-core             |
| `queue_schema_migrations`     |             1 / — | D1-only                   | queue-core             |
| `repo_task_lane_ledger`       |    10,959 / 9,748 | +1,211 (D1-ahead)         | queue-core             |
| `reprioritize_sync_outbox`    |             1 / — | D1-only                   | queue-core             |
| `task_deps`                   |           851 / — | D1-only                   | queue-core             |
| `task_history`                |        13,240 / — | D1-only                   | queue-core             |
| `task_notes`                  |           211 / — | D1-only                   | queue-core             |
| `tasks`                       |   25,606 / 21,183 | +4,423 (D1-ahead)         | queue-core             |
| `worker_session_assignments`  |            30 / — | D1-only                   | queue-core             |
| `workers`                     |         152 / 129 | +23 (D1-ahead)            | queue-core             |

## Result and limit

The table-name inventory separates queue task state from queue extensions, mirror/telemetry, placement coordination, backup metadata, and the adjacent decisions store. It gives migration reviewers a schema-owner map for follow-up, but it does **not** explain any numeric delta or prove row-level parity. The cutover parity criterion remains unchecked until the relevant live-state rows and migration history have a verified, per-table reconciliation (or a recorded explanation grounded in that evidence). No rows were copied, deleted, or changed by this review.
