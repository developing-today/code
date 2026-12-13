-- 0028_lane_rls.sql — enable ROW LEVEL SECURITY on the two agent-schema
-- tables the migration corpus never covered (audit #24669 gap 2, #24835):
--   * agent.lanes                  (created by 0020_lane_identity.sql)
--   * agent.repo_task_lane_ledger  (created by 0000_bootstrap_clean_room.sql)
-- Every sibling table in schema agent is RLS-enabled (see 0001_agent.sql).
-- No policies are created: with RLS enabled and no permissive policy in
-- force, anon/authenticated are default-denied, matching the corpus
-- posture; the table owner and service_role (BYPASSRLS) keep their
-- existing access, so fleet's owner-path jobs are unaffected.
-- FORCE ROW LEVEL SECURITY is deliberately NOT set here — that is the
-- separate decision tracked in #24834.

alter table agent.lanes                 enable row level security;
alter table agent.repo_task_lane_ledger enable row level security;
