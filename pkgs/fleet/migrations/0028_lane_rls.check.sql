-- 0028_lane_rls.check.sql — post-apply verification for 0028_lane_rls.sql
-- (#24835). Oracle: both tables report relrowsecurity = true in pg_class.
do $$
begin
  if not (select relrowsecurity from pg_class where oid = 'agent.lanes'::regclass) then
    raise exception 'agent.lanes does not have ROW LEVEL SECURITY enabled';
  end if;
  if not (select relrowsecurity from pg_class where oid = 'agent.repo_task_lane_ledger'::regclass) then
    raise exception 'agent.repo_task_lane_ledger does not have ROW LEVEL SECURITY enabled';
  end if;
  raise notice 'OK: agent.lanes and agent.repo_task_lane_ledger have ROW LEVEL SECURITY enabled';
end $$;
