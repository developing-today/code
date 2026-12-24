-- Close the default-deny RLS gaps identified by #24835.
-- Match existing agent tables: enable, but do not force, RLS. With no policies,
-- roles subject to RLS cannot access rows; owner maintenance behavior is preserved.
begin;

alter table agent.lanes enable row level security;
alter table agent.repo_task_lane_ledger enable row level security;

commit;
