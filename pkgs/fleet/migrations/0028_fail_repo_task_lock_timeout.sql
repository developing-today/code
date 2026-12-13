-- 0028_fail_repo_task_lock_timeout.sql — #24347: bound the lock wait in
-- agent.fail_repo_task (follow-up from the #24054 conformance audit).
--
-- The 0008 definition locks the task row with a plain `for update;` — no
-- SKIP LOCKED, no NOWAIT, and no lock_timeout anywhere in the pkgs/fleet
-- migration slice — so a fail call on a row locked by another transaction
-- can block indefinitely. It was the only locking SELECT in the audited
-- slice (0001, 0007, 0008, 0012, 0020, 0021, plus the live claim body in
-- 0022) with an unbounded wait.
--
-- This is NOT a claim query: the lock is owner-guarded
-- (`where id = p_task_id and worker_id = p_worker and status = 'claimed'`)
-- on a row the caller already claims, so SKIP LOCKED would be wrong — a
-- skipped row would surface as the misleading 'not claimed by' exception.
-- The fix is a bounded wait instead:
--
--   * `set local lock_timeout = '5s'` as the function's first statement
--     (transaction-local; never leaks into the caller's session), and
--   * the locking SELECT wrapped so a lock_timeout expiry
--     (SQLSTATE lock_not_available, 55P03) is re-raised with a distinct
--     message naming the contention — distinguishable from the
--     not-claimed-by-caller case (generic raise, SQLSTATE P0001) both by
--     message text and by SQLSTATE, so callers can retry the fail call
--     instead of misreading it as a lost claim.
--
-- Everything else is the 0008 body verbatim: attempt policy (transient
-- requeue with 15 min / 45 min backoff, terminal 'failed' / 'blocked'),
-- lease deletion, and the 'failed' event are unchanged.
--
-- Additive and reversible: recreating the 0008 definition of
-- agent.fail_repo_task restores the prior state; no data is rewritten.

begin;

-- ------------------------------------------------------------ fail (pilot) ---
-- Attempt policy (design): transient failures requeue with backoff — 15 min
-- after attempt 1, 45 min after attempt 2 — while attempts remain. When the
-- cap is hit, or the failure is deterministic, the task ends 'failed', or
-- 'blocked' when p_reason_class = 'blocked'. The global fail_task is untouched.
-- Lock policy (#24347): the owner-guarded row lock waits at most 5 s
-- (lock_timeout, transaction-local); on expiry the call raises
-- lock_not_available with a contention-specific message instead of hanging.
create or replace function agent.fail_repo_task(
  p_task_id bigint, p_worker text, p_error text,
  p_reason_class text default 'transient')
returns agent.tasks language plpgsql as $$
declare t agent.tasks; requeue boolean; delay_s integer;
begin
  set local lock_timeout = '5s';
  begin
    select * into t from agent.tasks
     where id = p_task_id and worker_id = p_worker and status = 'claimed'
     for update;
  exception
    when lock_not_available then
      raise exception 'fail_repo_task: task % is locked by another transaction (lock wait exceeded); retry the fail call', p_task_id
        using errcode = 'lock_not_available';
  end;
  if not found then
    raise exception 'fail_repo_task: task % is not claimed by %', p_task_id, p_worker;
  end if;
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
         result = coalesce(result, '{}'::jsonb)
                  || jsonb_build_object('reason_class',
                                        coalesce(p_reason_class, 'transient')),
         updated_at = now()
   where id = p_task_id returning * into t;
  delete from agent.leases where task_id = p_task_id;
  insert into agent.events (worker_id, task_id, kind, detail)
  values (p_worker, p_task_id, 'failed',
          jsonb_build_object('error', p_error,
                             'reason_class', coalesce(p_reason_class, 'transient'),
                             'requeued', requeue, 'via', 'fail_repo_task'));
  return t;
end $$;

-- ----------------------------------------------------------------- grants ---
-- CREATE OR REPLACE preserves the 0008 grants; restated for completeness,
-- matching 0008 / 0005_grants.sql.
grant execute on function agent.fail_repo_task(bigint, text, text, text)   to service_role, authenticated;

commit;
