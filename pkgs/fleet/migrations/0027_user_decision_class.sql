-- 0027_user_decision_class.sql — #13507 slice A4: the block reason class
-- `drew_decision` gains its role-term successor `user_decision`.
--
-- The #13507 inventory rule for this value (stored as
-- `result.reason_class` on task rows): add `user_decision` to the class
-- list and to the view in a NEW migration, keep `drew_decision` in
-- both; never edit migration 0021 in place. Stored rows carrying the
-- old class keep classifying exactly as before; new writers may emit
-- the new class and it classifies the same way.
--
-- The only consumer of the class list in SQL is the
-- agent.task_waiting_class view (defined by 0021, untouched since).
-- This migration replaces the view with the identical definition plus
-- 'user_decision' in the person-answer reason-class list. The Rust
-- side (fleet-queue person_wait::PERSON_WAIT_CLASSES) gains the same
-- class in the same change.
--
-- Additive and reversible: dropping the view and recreating the 0021
-- definition restores the prior state; no data is rewritten.

begin;

-- ----------------------------------------------------- waiting_class view
create or replace view agent.task_waiting_class as
select
  t.id as task_id,
  t.queue,
  t.status,
  (t.ready_condition ->> 'kind') as wait_kind,
  t.check_outcome,
  t.last_checked_at,
  case
    -- person-answer: an explicit person condition, an escalation block,
    -- or an open attention marker beats every other class — including a
    -- stale finding (check_outcome = 'stale' never lowers this class).
    when (t.ready_condition ->> 'kind') = 'person_answer'
      or (t.status = 'blocked'
          and t.result ->> 'reason_class' in
              ('escalated-to-user', 'drew_decision', 'user_decision',
               'person-answer'))
      or (t.progress -> 'attention' ->> 'state') = 'open'
      then 'person-answer'
    when t.status = 'needs_review'
      or (t.ready_condition ->> 'kind') in ('review', 'codex_review',
                                            'pr_review')
      then 'review'
    when t.status = 'blocked'
      or (t.ready_condition ->> 'kind') = 'blocked_on_task'
      or ((t.ready_condition ->> 'kind') = 'task_terminal'
          and coalesce(bt.status, '') not in ('done', 'cancelled'))
      or ((t.ready_condition ->> 'kind') = 'task_status'
          and bt.status is distinct from
              (t.ready_condition ->> 'status'))
      then 'blocked'
    when (t.ready_condition ->> 'kind') in
           ('ci', 'ci_green', 'external', 'upstream_pr', 'pr_merged',
            'issue_closed')
      or (t.progress ->> 'stage') = 'awaiting_ci'
      then 'ci/external'
    when (t.ready_condition ->> 'kind') in ('capacity', 'quota_reset',
                                            'time')
      or (t.status = 'queued' and t.not_before is not null
          and t.not_before > now())
      then 'capacity'
    when t.status = 'claimed' then 'working'
    else 'queued'
  end as waiting_class
from agent.tasks t
left join agent.tasks bt
  on (t.ready_condition ->> 'kind') in
       ('blocked_on_task', 'task_terminal', 'task_status')
 and (t.ready_condition ->> 'task_id') ~ '^[0-9]+$'
 and bt.id = (t.ready_condition ->> 'task_id')::bigint
where t.status not in ('done', 'failed', 'cancelled');

grant select on agent.task_waiting_class to service_role, authenticated, anon;

commit;

notify pgrst, 'reload schema';
