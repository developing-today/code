-- 0028_rls_lanes_ledger.sql — enable ROW LEVEL SECURITY on the two agent
-- tables the #24669 audit found never RLS-enabled (#24835).
--
-- Of the 66 schema-qualified tables created by this migration corpus, 63
-- carry `enable row level security`; the only exceptions were:
--   * agent.lanes                  (created by 0020_lane_identity.sql)
--   * agent.repo_task_lane_ledger  (created by 0000_bootstrap_clean_room.sql)
-- Every sibling table in schema agent is RLS-enabled, with the corpus
-- posture that non-owner roles are default-denied until policies exist
-- (there are currently no CREATE POLICY statements in the corpus; the
-- policy/NOBYPASSRLS work is #24838, FORCE is #24834).
--
-- This migration brings the two tables to the same posture. It changes
-- no data and no grants semantics beyond the per-table service_role
-- grant every RLS-enabled agent table carries (cf. 0023); the grant is
-- idempotent for tables already covered by 0005's default privileges.

alter table agent.lanes enable row level security;

grant all on agent.lanes to service_role;

alter table agent.repo_task_lane_ledger enable row level security;

grant all on agent.repo_task_lane_ledger to service_role;
