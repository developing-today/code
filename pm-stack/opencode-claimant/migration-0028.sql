-- migration-0028: bound the lock wait in fail_repo_task /
-- bind_repo_task_lane_session (#24378, follow-up from the #24054
-- conformance audit).
--
-- In migrations 0021-0027 the owner-guarded locking SELECTs of these
-- two functions use plain FOR UPDATE with no bound on the wait --
-- lock_timeout and NOWAIT appear nowhere in the claimant slice:
--
--   * agent.fail_repo_task (migration-0023): `for update;` on the
--     claimed task row.
--   * agent.bind_repo_task_lane_session (migration-0027, the current
--     live definition): `for update;` on the task row, and on the
--     lane-ledger row in the recovery branch. Migration-0024 added
--     the task-row lock to fix a lock-order deadlock, but the wait
--     itself stayed unbounded: a contended bind or fail call can
--     block indefinitely.
--
-- These are NOT claim queries: the locks are owner-guarded on a
-- specific row, so SKIP LOCKED would be wrong (a skipped row would
-- surface as the misleading not-claimed / no-ledger-row exception --
-- same reasoning as the pkgs/fleet twin fix, #24347). The fix is a
-- bounded wait, identical in shape to #24347:
--
--   * `set local lock_timeout = '5s'` as each function's first
--     statement (transaction-local; never leaks into the caller's
--     session), and
--   * the body wrapped so a lock_timeout expiry (SQLSTATE
--     lock_not_available, 55P03) is re-raised with a distinct
--     message naming the contention -- distinguishable from the
--     not-claimed / no-ledger-row cases (generic raise, SQLSTATE
--     P0001) both by message text and by SQLSTATE, so callers can
--     retry instead of misreading contention as a lost claim.
--
-- Function bodies are the current live definitions verbatim
-- (fail_repo_task from migration-0023, bind_repo_task_lane_session
-- from migration-0027) apart from the lock_timeout statement and the
-- wrapping block: attempt policy, binding clear/set behaviour,
-- recovery guards and event rows are unchanged.
--
-- Additive and reversible: recreating the migration-0023 /
-- migration-0027 definitions restores the prior state; no data is
-- rewritten.

-- ---------------------------------------------------------------------
-- 1. fail_repo_task: bounded lock wait (body is migration-0023's,
--    plus the lock bound)
-- ---------------------------------------------------------------------
CREATE OR REPLACE FUNCTION agent.fail_repo_task(p_task_id bigint, p_worker text, p_error text, p_reason_class text DEFAULT 'transient'::text)
 RETURNS agent.tasks
 LANGUAGE plpgsql
AS $function$
declare t agent.tasks; requeue boolean; delay_s integer; v_old_session text;
begin
  set local lock_timeout = '5s';
  begin
  select * into t from agent.tasks
   where id = p_task_id and worker_id = p_worker and status = 'claimed'
   for update;
  if not found then
    raise exception 'fail_repo_task: task % is not claimed by %', p_task_id, p_worker;
  end if;
  v_old_session := t.progress ->> 'session_id';
  requeue := (coalesce(p_reason_class, 'transient') = 'transient')
             and t.attempts < t.max_attempts;
  delay_s := case when t.attempts <= 1 then 900 else 2700 end;
  update agent.tasks
     set status = case when requeue then 'queued'
                       when p_reason_class = 'blocked' then 'blocked'
                       else 'failed' end,
         worker_id = null, lease_until = null,
         not_before = case when requeue
                           then now() + make_interval(secs => delay_s)
                           else not_before end,
         last_error = p_error,
         progress = case when requeue and v_old_session is not null
                       then (coalesce(progress, '{}'::jsonb) - 'session_id' - 'launched_by')
                            || jsonb_build_object('session_cleared', jsonb_build_object(
                                 'session_id', v_old_session,
                                 'cleared_at', to_jsonb(now()),
                                 'via', 'fail_repo_task'))
                       else progress end,
         result = coalesce(result, '{}'::jsonb)
                  || jsonb_build_object('reason_class',
                                        coalesce(p_reason_class, 'transient')),
         updated_at = now()
   where id = p_task_id returning * into t;
  delete from agent.leases where task_id = p_task_id;
  if requeue and v_old_session is not null then
    update agent.repo_task_lane_ledger
       set session_id = null, updated_at = now()
     where task_id = p_task_id and session_id is not null;
    insert into agent.events (worker_id, task_id, kind, detail)
    values (p_worker, p_task_id, 'session_binding_cleared',
            jsonb_build_object('session_id', v_old_session,
                               'via', 'fail_repo_task'));
  end if;
  insert into agent.events (worker_id, task_id, kind, detail)
  values (p_worker, p_task_id, 'failed',
          jsonb_build_object('error', p_error,
                             'reason_class', coalesce(p_reason_class, 'transient'),
                             'requeued', requeue,
                             'cleared_session_id', case when requeue then v_old_session end,
                             'via', 'fail_repo_task'));
  return t;
  exception
    when lock_not_available then
      raise exception 'fail_repo_task: task % is locked by another transaction (lock wait exceeded); retry the fail call', p_task_id
        using errcode = 'lock_not_available';
  end;
end $function$;

-- ---------------------------------------------------------------------
-- 2. bind_repo_task_lane_session: bounded lock wait (body is
--    migration-0027's, plus the lock bound)
-- ---------------------------------------------------------------------
CREATE OR REPLACE FUNCTION agent.bind_repo_task_lane_session(p_task_id bigint, p_worker text, p_session_id text, p_launched_by text DEFAULT 'opencode-claimant'::text)
 RETURNS agent.repo_task_lane_ledger
 LANGUAGE plpgsql
AS $function$
declare
  t agent.tasks;
  row_out agent.repo_task_lane_ledger;
  recovery_reason text;
begin
  set local lock_timeout = '5s';
  begin
  select * into t from agent.tasks where id = p_task_id for update;
  if not found then
    raise exception 'bind_repo_task_lane_session: task % does not exist', p_task_id;
  end if;

  -- Recovery branch (restored from migration-0022): the claimant
  -- uses these reserved launched_by values only after the old
  -- session is verified deleted-while-zero-message or verified
  -- absent, and only after the task lease has expired. Matching
  -- both stores before changing either makes recovery an atomic
  -- compare-and-clear rather than a progress-only checkpoint.
  if p_launched_by in (
       'opencode-claimant-recovery:zero-message-deleted',
       'opencode-claimant-recovery:gone-session',
       'opencode-claimant-recovery:error-stopped'
     ) then
    if p_worker is distinct from 'opencode-claimant' then
      raise exception 'bind_repo_task_lane_session: recovery must be performed by opencode-claimant';
    end if;
    if p_session_id is null or btrim(p_session_id) = '' then
      raise exception 'bind_repo_task_lane_session: recovery requires the prior session id';
    end if;
    select * into row_out from agent.repo_task_lane_ledger
     where task_id = p_task_id for update;
    if not found then
      raise exception 'bind_repo_task_lane_session: no lane ledger row for task %', p_task_id;
    end if;
    if t.lease_until is not null and t.lease_until > now() then
      raise exception 'bind_repo_task_lane_session: recovery for task % requires an expired lease (lease_until %)', p_task_id, t.lease_until;
    end if;
    if t.status is distinct from 'claimed'
       or coalesce(t.progress ->> 'lane', '') <> 'opencode'
       or t.progress ->> 'session_id' is distinct from p_session_id
       or row_out.assigned_lane is distinct from 'opencode'
       or row_out.session_id is distinct from p_session_id then
      raise exception 'bind_repo_task_lane_session: recovery binding mismatch for task %', p_task_id;
    end if;
    if t.max_attempts is not null
       and coalesce(t.attempts, 0) >= t.max_attempts then
      raise exception 'bind_repo_task_lane_session: recovery attempts exhausted for task %', p_task_id;
    end if;

    recovery_reason := case p_launched_by
      when 'opencode-claimant-recovery:zero-message-deleted'
        then 'verified zero-message session deleted before recovery'
      when 'opencode-claimant-recovery:error-stopped'
        then 'verified error-stopped session deleted before recovery'
      else 'bound session verified absent before recovery'
    end;

    update agent.repo_task_lane_ledger
       set session_id = null, updated_at = now()
     where task_id = p_task_id
    returning * into row_out;
    update agent.tasks
       set attempts = coalesce(attempts, 0) + 1,
           progress = coalesce(progress, '{}'::jsonb)
                      || jsonb_build_object(
                           'session_id', null::text,
                           'launched_by', null::text,
                           'stage', 'launch_failed',
                           'launch_failed_session_id', p_session_id,
                           'launch_failed_at', now(),
                           'launch_failed_reason', recovery_reason),
           updated_at = now()
     where id = p_task_id;
    insert into agent.events (worker_id, task_id, kind, detail)
    values (p_worker, p_task_id, 'lane_session_recovered',
            jsonb_build_object('session_id', p_session_id,
                               'reason', recovery_reason,
                               'stage', 'launch_failed',
                               'via', 'bind_repo_task_lane_session'));
    return row_out;
  end if;

  if t.status <> 'claimed' or t.lease_until is null or t.lease_until <= now() then
    raise exception 'bind_repo_task_lane_session: task % is not claimed with a live lease (status %, lease_until %)',
      p_task_id, t.status, t.lease_until;
  end if;
  select * into row_out from agent.repo_task_lane_ledger
   where task_id = p_task_id;
  if not found then
    raise exception 'bind_repo_task_lane_session: no lane ledger row for task %', p_task_id;
  end if;
  if row_out.session_id is not null and row_out.session_id <> p_session_id then
    raise exception 'bind_repo_task_lane_session: task % already bound to session %', p_task_id, row_out.session_id;
  end if;
  update agent.repo_task_lane_ledger
     set session_id = p_session_id, updated_at = now()
   where task_id = p_task_id
  returning * into row_out;
  update agent.tasks
     set progress = coalesce(progress, '{}'::jsonb)
                    || jsonb_build_object('session_id', p_session_id,
                                          'launched_by', p_launched_by),
         updated_at = now()
   where id = p_task_id;
  insert into agent.events (worker_id, task_id, kind, detail)
  values (p_worker, p_task_id, 'lane_session_bound',
          jsonb_build_object('session_id', p_session_id,
                             'launched_by', p_launched_by,
                             'via', 'bind_repo_task_lane_session'));
  return row_out;
  exception
    when lock_not_available then
      raise exception 'bind_repo_task_lane_session: task % is locked by another transaction (lock wait exceeded); retry the bind call', p_task_id
        using errcode = 'lock_not_available';
  end;
end $function$;
