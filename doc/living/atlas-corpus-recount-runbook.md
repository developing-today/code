---
created: 2026-12-03
last-modified: 2026-12-23
revision: 2
---

# Atlas corpus recount runbook (#9097)

This runbook is how Atlas's corpus and source counts are re-measured, so a
published number always carries the time it was measured. It promotes the
recount procedure from the [sources inventory](../atlas-sources-inventory.md)
(its "Recount procedure" section, steps 1 to 6) into a standing document and
adds the per-source recount commands that the inventory's later groups wrote.
The [continuous-ingestion design](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md)
§5 says why: each promote writes a census row, and a check fails when the
census goes stale (#18768). This runbook is the manual path for the stores the
sweeps do not read, and the way to reset that check.

## Rules

- Run on the laptop, the seat that holds the store credentials. Read-only
  access only: open SQLite stores with `sqlite3 -readonly` and
  `PRAGMA query_only`, and never copy a store to count it.
- Record, for every step: `measured_at` (UTC), the exact command, and the raw
  result. Then update that source's section of the inventory.
- Never copy a number forward from an earlier run. A step that cannot run
  (credential, token or store unreachable) is recorded as FAILED with the
  error, and the previous number stays, with its own date.
- The 2026-10-31 anchor (18,325 sessions / 122,124 messages / 107,639 chunks)
  is a historical census, never a current count.
- Credentials are resolved at run time (environment, Bitwarden, or a
  read-only token minted by the CLI). None is written into this repo, a note
  or an issue.

## Steps

1. **Canonical corpus.** Against the canonical DB
   (`~/atlas/turso-atlas/data/atlas.db`):
   `SELECT COUNT(*) FROM sessions; SELECT COUNT(*) FROM messages; SELECT COUNT(*) FROM chunks;`
   plus the Turso monolith's size and chunk count over HTTPS with a read-only
   token. Any drift from the last census retires it for that source; identical
   numbers still get a fresh `measured_at`.
2. **Fleet-queue store** (inventory §1a). `fleet queue health` for per-queue
   totals, then `SELECT COUNT(*)` per table over the queue-store read path
   (25 tables in `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs`
   `SCHEMA`): `tasks`, `leases`, `lanes`, `workers`, `checkpoints`,
   `repo_task_lane_ledger`, `worker_session_assignments`,
   `origination_mappings`, `events`, `task_history`, `task_notes`,
   `queue_links`, `task_deps`, `queue_schema_migrations`, `creation_outbox`,
   `creation_outbox_circuit`, `reprioritize_sync_outbox`, `merge_intents`,
   `placement_sessions`, `actions_exec_sessions`, `actions_exec_commands`,
   `actions_exec_io`, `placement_owner_state`, `placement_claims`,
   `placement_budgets`.
3. **Aggregator stores** (§1b). For each `getTursoStoreClient` caller in
   `pm-stack/aggregator/src/`: the backing DB and table, `SELECT COUNT(*)`,
   and `MAX(updated_at)` where the table has one.
4. **Boards** (§1b). Kaneo task counts per project; row counts per
   `planning/roadmaps/*.md` with the `git log` cursor; the Grist "Program
   roadmap" row count. Files are truth, Grist is a mirror, Kaneo is the
   execution layer; a Grist-only surplus is never a new source.
5. **Projector** (§1b). Per-table counts for links, comments by `kind`,
   deliveries and delivery errors, and `MAX(cursor)` per (repo, stream).
6. **GitHub** (§2). Paginated `gh api` over `orgs/<org>/repos?type=all` for
   `developing-today`, `developing-today-forks` and `Clustered-Computing`,
   and `/user/repos?visibility=all&affiliation=owner` filtered to
   `dezren39`; deduplicate by `owner/repo` and record the credential's
   visibility. Per repo: `issues?state=all` (pull requests separated),
   `pulls?state=all`, `commits`, and the default-branch recursive tree
   (truncated trees marked incomplete).
7. **Memory tree** (§3b).
   `find ~/memory -name '*.md' | wc -l; du -sh ~/memory; ls -la ~/MEMORY.md`.
8. **Chat export drops** (§3a). File count and bytes per drop dir, once the
   chats leg (#18762) names them.
9. **OpenCode** (§4a). Against `~/.local/share/opencode/opencode.db`,
   read-only: `count(*)` on `session_v2`; `max(rowid)` on `session_message`
   as an upper bound (a full count over the live file is optional); the
   legacy `session` count and how many lack a `session_v2` row; file size.
   List `opencode-local.db` too.
10. **ID node** (§5a). As root on the laptop:
    `du -sh /var/lib/private/id-primary; ls -la /var/lib/private/id-primary`,
    then the event count from the store's chain rows (sum of each author's
    next sequence number).
11. **Census row.** Write the step 1 result as a census row with
    `kind=manual` (`Registry::record_manual_census` in
    `pkgs/atlas-search/crates/atlas-core/src/stage.rs`, #18768). That resets
    the stale-census check (`Registry::check_census_freshness`, failing with
    `runbook/census-stale`).

## When to run

- Before any publish that reports corpus numbers, unless a census row from a
  promote is newer than the last cursor advance.
- Whenever the stale-census check fails.
- Otherwise at least weekly while any leg's cursor is advancing. Until the
  sweep schedules are on (#7969), a dated manual run is the only recount.

A publish whose numbers equal the previous publish without a newer census is
a defect, not a steady state.

## Change log

- r1 (2026-12-03): Created from the sources inventory's recount procedure
  (steps 1 to 6) plus the recount commands of inventory §§2, 3a, 3b, 4a and
  5a, and the census-row step from the continuous-ingestion design (#9097).
- r2 (2026-12-23): Synced Step 2 fleet-queue table list to all 25 tables in
  `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs` (`SCHEMA`) and added
  the exact `atlas-core` source path in Step 11.

## Schedule-registry cross-reference

Recurring Atlas documentation, search test, and fleet-queue D1 backup jobs related to this recount runbook are tracked in [doc/fleet-schedule-registry.md](../fleet-schedule-registry.md):

- **Surface 4 (GitHub Actions schedules):**
  - `atlas-docs.yml` (`push` to `main`, `17 7 * * *` daily UTC + `workflow_dispatch`).
  - `atlas-search-pr.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `atlas-search-worker-tests.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `fleet-queue-backup-d1.yml` (`15 2 * * *` and `45 10,16,22 * * *` UTC + `workflow_dispatch`).
