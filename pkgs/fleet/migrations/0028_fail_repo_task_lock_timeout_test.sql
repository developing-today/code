-- 0028 synthetic test (live DB, shadow queue, synthetic worker):
--   1. the live definition of agent.fail_repo_task carries the bounded
--      wait (lock_timeout) and the contention-specific message;
--   2. uncontended happy path unchanged: enqueue -> claim -> fail
--      (transient, attempts remain) requeues the task and drops the lease;
--   3. not-claimed path unchanged: failing a task claimed by another
--      worker raises the original 'not claimed by' error (P0001), NOT
--      the contention error.
-- The contended-row case needs two sessions and is exercised by the
-- verification harness, not here: session A takes `select ... for update`
-- on the claimed row and holds it; session B calls fail_repo_task and
-- must raise lock_not_available (55P03) with the 'locked by another
-- transaction' message within ~5 s instead of hanging.
-- Run AFTER applying 0028_fail_repo_task_lock_timeout.sql. Raises on any
-- failure. Leaves the synthetic task queued as evidence; the operator
-- cancels it as cleanup after reading the evidence.

-- 0. synthetic worker (leases.worker_id references agent.workers)
insert into agent.workers (id, role, display_name)
values ('test-worker-24347', 'test', 'Synthetic fail_repo_task lock test (#24347)')
on conflict (id) do nothing;

-- 1. definition carries the bounded wait + distinct contention message
do $$
declare def text;
begin
  select pg_get_functiondef(p.oid) into def
    from pg_proc p join pg_namespace n on n.oid = p.pronamespace
   where n.nspname = 'agent' and p.proname = 'fail_repo_task';
  if def is null then
    raise exception 'defcheck: agent.fail_repo_task not found'; end if;
  if position('lock_timeout' in def) = 0 then
    raise exception 'defcheck: fail_repo_task has no lock_timeout bound'; end if;
  if position('locked by another transaction' in def) = 0 then
    raise exception 'defcheck: fail_repo_task has no contention message'; end if;
end $$;

-- 2. enqueue -> claim -> fail (transient) requeues
select (agent.enqueue_repo_task(
  'repo-health-code-shadow', 'Synthetic fail lock test (#24347)', 'test body',
  '{"schema":"repo-task/v1","repo":"developing-today/code","kind":"triage"}'::jsonb,
  'repo-health:v1:test:fail-lock-timeout:24347', 42, null, 3)).id as step2_id;

select (agent.claim_repo_task(
  'test-worker-24347', 'repo-health-code-shadow', 2700)).id as step2_claimed_id;

do $$
declare t agent.tasks;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:fail-lock-timeout:24347';
  if t.status <> 'claimed' or t.worker_id <> 'test-worker-24347' then
    raise exception 'step2: expected claimed by test-worker-24347, got status=% worker=%',
      t.status, t.worker_id; end if;
  perform agent.fail_repo_task(t.id, 'test-worker-24347',
                               'synthetic failure (#24347)', 'transient');
  select * into t from agent.tasks where id = t.id;
  if t.status <> 'queued' then
    raise exception 'step2: expected requeue to queued, got %', t.status; end if;
  if t.worker_id is not null or t.lease_until is not null then
    raise exception 'step2: claim fields not cleared (worker=%, lease=%)',
      t.worker_id, t.lease_until; end if;
  if exists (select 1 from agent.leases where task_id = t.id) then
    raise exception 'step2: lease row not deleted'; end if;
  if t.last_error <> 'synthetic failure (#24347)' then
    raise exception 'step2: last_error not recorded: %', t.last_error; end if;
end $$;

-- 3. not-claimed path: claim again, then fail as a different worker ->
--    original 'not claimed by' error, not the contention error
select (agent.claim_repo_task(
  'test-worker-24347', 'repo-health-code-shadow', 2700)).id as step3_claimed_id;

do $$
declare t agent.tasks; msg text; state text;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:fail-lock-timeout:24347';
  if t.status <> 'claimed' then
    raise exception 'step3: expected claimed, got %', t.status; end if;
  begin
    perform agent.fail_repo_task(t.id, 'some-other-worker',
                                 'synthetic wrong-owner fail (#24347)',
                                 'transient');
    raise exception 'step3: wrong-owner fail unexpectedly succeeded';
  exception when others then
    get stacked diagnostics msg = message_text, state = returned_sqlstate;
    if msg like 'step3:%' then raise; end if;
    if position('is not claimed by' in msg) = 0 then
      raise exception 'step3: expected not-claimed error, got [%] %', state, msg; end if;
    if state = '55P03' then
      raise exception 'step3: not-claimed case must not surface lock_not_available'; end if;
  end;
end $$;
