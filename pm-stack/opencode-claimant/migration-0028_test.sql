-- migration-0028 synthetic test (live DB, shadow queue, synthetic
-- worker) for #24378:
--   1. the live definitions of agent.fail_repo_task and
--      agent.bind_repo_task_lane_session carry the bounded wait
--      (lock_timeout) and the contention-specific message;
--   2. bind happy path unchanged: enqueue -> claim -> assign ->
--      bind stamps the session on the ledger row and in
--      tasks.progress;
--   3. bind guard paths unchanged: binding an already-bound task to
--      a different session raises 'already bound to session'
--      (P0001), and binding a missing task raises 'does not exist'
--      (P0001) -- neither surfaces the contention error;
--   4. fail happy path unchanged: fail (transient, attempts remain)
--      requeues the task, drops the lease, and clears the binding
--      (migration-0023 behaviour);
--   5. fail not-claimed path unchanged: failing a task claimed by
--      another worker raises the original 'is not claimed by'
--      error (P0001), NOT the contention error.
-- The contended-row cases need two sessions and are exercised by
-- the verification harness, not here: session A takes
-- `select ... for update` on the claimed row and holds it; session
-- B calls fail_repo_task / bind_repo_task_lane_session and must
-- raise lock_not_available (55P03) with the 'locked by another
-- transaction' message within ~5 s instead of hanging.
-- Run AFTER applying migration-0028.sql on top of the pkgs/fleet
-- chain + claimant migrations 0021-0027. Raises on any failure.
-- Leaves the synthetic task queued as evidence.

-- 0. synthetic worker (leases.worker_id references agent.workers)
insert into agent.workers (id, role, display_name)
values ('test-worker-24378', 'test', 'Synthetic claimant lock test (#24378)')
on conflict (id) do nothing;

-- 1. definitions carry the bounded wait + distinct contention message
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

  select pg_get_functiondef(p.oid) into def
    from pg_proc p join pg_namespace n on n.oid = p.pronamespace
   where n.nspname = 'agent' and p.proname = 'bind_repo_task_lane_session';
  if def is null then
    raise exception 'defcheck: agent.bind_repo_task_lane_session not found'; end if;
  if position('lock_timeout' in def) = 0 then
    raise exception 'defcheck: bind_repo_task_lane_session has no lock_timeout bound'; end if;
  if position('locked by another transaction' in def) = 0 then
    raise exception 'defcheck: bind_repo_task_lane_session has no contention message'; end if;
end $$;

-- 2. enqueue -> claim -> assign -> bind (happy path)
select (agent.enqueue_repo_task(
  'repo-health-code-shadow', 'Synthetic claimant lock test (#24378)', 'test body',
  '{"schema":"repo-task/v1","repo":"developing-today/code","kind":"triage"}'::jsonb,
  'repo-health:v1:test:claimant-lock-timeout:24378', 42, null, 3)).id as step2_id;

select (agent.claim_repo_task(
  'test-worker-24378', 'repo-health-code-shadow', 2700)).id as step2_claimed_id;

do $$
declare t agent.tasks; led agent.repo_task_lane_ledger;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:claimant-lock-timeout:24378';
  if t.status <> 'claimed' or t.worker_id <> 'test-worker-24378' then
    raise exception 'step2: expected claimed by test-worker-24378, got status=% worker=%',
      t.status, t.worker_id; end if;
  perform agent.assign_repo_task_lane(t.id, 'test-worker-24378');
  select * into led from agent.repo_task_lane_ledger where task_id = t.id;
  if not found then
    raise exception 'step2: assign produced no ledger row'; end if;
  perform agent.bind_repo_task_lane_session(
    t.id, 'test-worker-24378', 'test-session-24378');
  select * into led from agent.repo_task_lane_ledger where task_id = t.id;
  if led.session_id <> 'test-session-24378' then
    raise exception 'step2: ledger session not bound, got %', led.session_id; end if;
  select * into t from agent.tasks where id = t.id;
  if t.progress ->> 'session_id' <> 'test-session-24378' then
    raise exception 'step2: progress.session_id not stamped, got %',
      t.progress ->> 'session_id'; end if;
end $$;

-- 3. bind guard paths: already-bound + missing task -> P0001 errors
do $$
declare t agent.tasks; msg text; state text;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:claimant-lock-timeout:24378';
  begin
    perform agent.bind_repo_task_lane_session(
      t.id, 'test-worker-24378', 'some-other-session');
    raise exception 'step3: re-bind to a different session unexpectedly succeeded';
  exception when others then
    get stacked diagnostics msg = message_text, state = returned_sqlstate;
    if msg like 'step3:%' then raise; end if;
    if position('already bound to session' in msg) = 0 then
      raise exception 'step3: expected already-bound error, got [%] %', state, msg; end if;
    if state = '55P03' then
      raise exception 'step3: already-bound case must not surface lock_not_available'; end if;
  end;
  begin
    perform agent.bind_repo_task_lane_session(
      999999999, 'test-worker-24378', 'test-session-24378');
    raise exception 'step3: bind of a missing task unexpectedly succeeded';
  exception when others then
    get stacked diagnostics msg = message_text, state = returned_sqlstate;
    if msg like 'step3:%' then raise; end if;
    if position('does not exist' in msg) = 0 then
      raise exception 'step3: expected does-not-exist error, got [%] %', state, msg; end if;
    if state = '55P03' then
      raise exception 'step3: missing-task case must not surface lock_not_available'; end if;
  end;
end $$;

-- 4. fail (transient) requeues, drops the lease, clears the binding
do $$
declare t agent.tasks; led agent.repo_task_lane_ledger;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:claimant-lock-timeout:24378';
  perform agent.fail_repo_task(t.id, 'test-worker-24378',
                               'synthetic failure (#24378)', 'transient');
  select * into t from agent.tasks where id = t.id;
  if t.status <> 'queued' then
    raise exception 'step4: expected requeue to queued, got %', t.status; end if;
  if t.worker_id is not null or t.lease_until is not null then
    raise exception 'step4: claim fields not cleared (worker=%, lease=%)',
      t.worker_id, t.lease_until; end if;
  if exists (select 1 from agent.leases where task_id = t.id) then
    raise exception 'step4: lease row not deleted'; end if;
  if t.last_error <> 'synthetic failure (#24378)' then
    raise exception 'step4: last_error not recorded: %', t.last_error; end if;
  if t.progress ->> 'session_id' is not null then
    raise exception 'step4: binding not cleared from progress'; end if;
  select * into led from agent.repo_task_lane_ledger where task_id = t.id;
  if led.session_id is not null then
    raise exception 'step4: binding not cleared from ledger'; end if;
end $$;

-- 5. not-claimed path: claim again, then fail as a different worker
-- (the step-4 transient fail requeues with the standard backoff,
-- migration-0023: not_before = now() + 900s at attempts <= 1; clear it
-- on the synthetic row so the re-claim below is immediate -- fixed by
-- lane 1552-N after the first harness run exposed the oversight)
update agent.tasks set not_before = null
 where dedupe_key = 'repo-health:v1:test:claimant-lock-timeout:24378';

select (agent.claim_repo_task(
  'test-worker-24378', 'repo-health-code-shadow', 2700)).id as step5_claimed_id;

do $$
declare t agent.tasks; msg text; state text;
begin
  select * into t from agent.tasks
   where dedupe_key = 'repo-health:v1:test:claimant-lock-timeout:24378';
  if t.status <> 'claimed' then
    raise exception 'step5: expected claimed, got %', t.status; end if;
  begin
    perform agent.fail_repo_task(t.id, 'some-other-worker',
                                 'synthetic wrong-owner fail (#24378)',
                                 'transient');
    raise exception 'step5: wrong-owner fail unexpectedly succeeded';
  exception when others then
    get stacked diagnostics msg = message_text, state = returned_sqlstate;
    if msg like 'step5:%' then raise; end if;
    if position('is not claimed by' in msg) = 0 then
      raise exception 'step5: expected not-claimed error, got [%] %', state, msg; end if;
    if state = '55P03' then
      raise exception 'step5: not-claimed case must not surface lock_not_available'; end if;
  end;
end $$;
