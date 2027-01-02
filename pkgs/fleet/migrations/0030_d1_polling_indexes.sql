-- 0030_d1_polling_indexes.sql — covering indexes for the fleet-queue
-- D1 polling shapes measured in #36376 (2027-01-01/02 query
-- analytics). Applied live to D1 `fleet-queue`
-- (c17186b0-e27f-4b0b-9429-54c1ecf2f4fb) on 2027-01-02 via the
-- Cloudflare D1 API; every statement is idempotent so re-applying
-- this file is a no-op. Before/after rows_read per query, live:
--   placement_claims confirmed scan   6,445 -> 9
--   github_app_check_runs by run id   4,205 -> 0
--   tasks by dedupe_key              26,684 -> 0
--   tasks done by completed_at       47,634 -> 10

-- Coordinator sweep: confirmed-claim scans by kind (was SCAN
-- placement_claims, ~6.1k rows/query, ~4k queries/35h) and the
-- expired-hold sweep by state+expires_at.
CREATE INDEX IF NOT EXISTS placement_claims_state_kind_run
  ON placement_claims(state, kind, run_id, updated_at, handle);
CREATE INDEX IF NOT EXISTS placement_claims_state_expires
  ON placement_claims(state, expires_at);
CREATE INDEX IF NOT EXISTS placement_claims_state_created
  ON placement_claims(state, created_at);

-- Event drains/counts: kind+id range (was kind index + filter,
-- ~13.9k rows/query) and per-task kind history (~2.2k rows/query).
CREATE INDEX IF NOT EXISTS events_kind_id ON events(kind, id);
CREATE INDEX IF NOT EXISTS events_task_kind_id ON events(task_id, kind, id);

-- github-ci conductor: check-run lookup by workflow run (was SCAN)
-- and the queued/in-progress sweep by status+dispatch time.
CREATE INDEX IF NOT EXISTS github_app_check_runs_workflow_run
  ON github_app_check_runs(workflow_run_id);
CREATE INDEX IF NOT EXISTS github_app_check_runs_status_dispatched
  ON github_app_check_runs(status, dispatched_at);

-- Actions exec IO polling by handle (index was cmd_id-first).
CREATE INDEX IF NOT EXISTS actions_exec_io_handle_id
  ON actions_exec_io(handle, id);

-- Recent-completions read: status + completed_at order, covering.
CREATE INDEX IF NOT EXISTS tasks_status_completed
  ON tasks(status, completed_at DESC, id DESC, queue, worker_id);

-- Enqueue dedupe probe without a queue qualifier (the existing
-- index is queue-first).
CREATE INDEX IF NOT EXISTS tasks_dedupe_key_only
  ON tasks(dedupe_key) WHERE dedupe_key IS NOT NULL;

-- Claim pick: live statuses only, in pick order. The pick SELECT
-- exposes its implied `status IN ('queued','parked','handed_off')`
-- conjunct, so the planner seeks this partial index (~186 live
-- rows) instead of scanning all ~26.7k tasks.
CREATE INDEX IF NOT EXISTS tasks_live_status_priority
  ON tasks(status, priority, created_at)
  WHERE status IN ('queued','parked','handed_off','blocked','claimed');

-- Status-scoped sweeps/grouping (blocked by queue, claimed/parked
-- by id).
CREATE INDEX IF NOT EXISTS tasks_status_id_queue
  ON tasks(status, id, queue);
