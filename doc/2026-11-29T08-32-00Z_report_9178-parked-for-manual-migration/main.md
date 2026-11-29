# #9178 §4 migration report — parked-for-manual audit of the live queue

- **Date:** 2026-11-29T08:32Z
- **Author:** worker felix (Muse lane), drawn via `fleet agent next`
- **Criterion:** #9178 §4 acceptance criterion 5 — "A migration report lists current
  parked-for-manual candidates and the disposition of each; no blanket conversion occurs."
- **Evidence supplement:** [`supplements/parked-tasks.json`](supplements/parked-tasks.json) —
  one row per parked task with its class and disposition.

## Method

At 2026-11-29T08:19–08:32Z the queue held **345 parked tasks**. Each one was read
individually (`fleet queue show <id> --json`, hosted read model) and classified from its
own record: queue, title, `not_before`, dependency fields, and the progress record the
parking lane left (`stage`, `resume_condition`, `next`, `text`, `reason`).

A task counts as a **parked-for-manual candidate** only when its record shows the park
exists because the task is waiting for a human or a named session to claim it — the §4
spec's own test ("convert only those whose record shows they are waiting for a
human/named session"). Keyword resemblance is not enough, and 47 of the 53 keyword
hits failed that test on individual reading.

One measurement limit, recorded as its own issue (#16667): the hosted read model does
not project the structured `park_kind` / `wait_kind` / `ready_condition` / `manual_only`
fields the tasks table stores, so this audit classified from the progress prose lanes
actually write and read. Where the prose was thin, the task was left unconverted —
the benefit of the doubt goes against conversion, per the criterion.

## Result

| Class                                           | Count | Disposition                                                                |
| ----------------------------------------------- | ----: | -------------------------------------------------------------------------- |
| Time parks (timer/backoff rechecks)             |   213 | Leave parked — not manual candidates                                       |
| Condition parks (stated event/condition resume) |    78 | Leave parked — not manual candidates                                       |
| Keyword hits, adjudicated not manual            |    47 | Leave parked — record shows a condition/event wait or lane-workable triage |
| **Parked-for-manual candidates**                | **6** | **Convert to `manual_only` — blocked on #16666 (below)**                   |

No blanket conversion occurred; no task was converted by this audit, for the reason in
the next section.

## The six candidates

|  Task | What it waits for                                                    | Record evidence                                                                                                             |
| ----: | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| 15864 | The Summit session (design mill: pool & effort system, #9399)        | "resume only on Summit/orchestrator disposition or explicit reassignment"; "body says summit session owns design-mill item" |
| 17413 | The design mill's bound Summit session (Fleet CA v0.3 resume, #9155) | "release to queue; do not re-claim on a workhorse lane"                                                                     |
| 24232 | A human reviewer                                                     | The deliverable is "Human-reviewed translations" for opencode#2811 — no lane can produce a human review                     |
| 25939 | The owner's answer (#8605)                                           | Title/record: "needs-drew: close the alert incident when the question is answered"                                          |
| 23911 | The owner (GitHub plan tier)                                         | Hands item: enabling org rulesets returns plan-tier 403 (#14295). **`not_before` already past — auto-claimable today**      |
| 26340 | A person (hands item)                                                | Record stage is `triaged-hands-item` (#1687). **`not_before` already past — auto-claimable today**                          |

Disposition for each: **convert to `manual_only`** as §4's migration bullet prescribes,
and leave parked until conversion is possible.

## Why none of the six is converted yet — #16666

There is no production path that sets `manual_only` on a task that already exists.
PR #14860 shipped the schema, the enqueue path, the automatic-pick exclusion and the
listings; the only `UPDATE tasks SET manual_only` in the tree is inside a test
(`batch_claim_manual_only_row_claims_through_by_id_path_9178`). No broker verb and no
`fleet queue` CLI verb performs the update, so §4 criterion 1's "update paths" is only
half shipped.

Filed and enqueued in the same pass:

- **#16666** — add the update verb (broker + CLI), mirroring the resume-update path's
  authorization and audit shape (PR #16650). Enqueued as task **26379**
  (repo-health-code-pilot). Its acceptance includes converting these six tasks through
  the new verb and recording the conversions on #9178.
- **#16667** — project `manual_only` / `park_kind` / `wait_kind` / `ready_condition`
  in the hosted read model and park detail in timeline events. Enqueued as task
  **26380** (repo-health-code-pilot).

Until #16666 lands, tasks 23911 and 26340 keep cycling through auto-claim and re-park;
the other four are held off only by future `not_before` values (2026-11-29 evening
through 2026-11-30), after which they join the same churn. That is the live cost of
the missing verb, and it is bounded to these six tasks.

## Near misses — read individually, deliberately not converted

- **20342** — waits on the Summit _chain_ (task 17413's dispatch plus rulings on
  #9155): an event gate on a sibling task, not a wait for a session to claim this one.
- **16928** — primary gate is a date (retention to 2027-02-04); the Drew-approval
  component matters only after it. Converting now would hide it from its dated wake.
- **20944** — three recorded gates; two are design-sequence/dependency conditions.
- **23879, 24700** — hands items in fact (an expired owner session; a Porkbun account
  action), but their _task records_ do not show a human wait. The criterion's rule is
  the record, so they stay parked; #16667 would settle both either way next audit.
- **24128** — "resume when owner resolves tests": the owner is an external PR author;
  an event condition.
- **26018** — the underlying issue is owner-blocked, but the task is a triage of that
  state, which is lane work and has been done by a lane.
- **16963, 17508** — physical/environmental event gates (gear check; a fresh graphical
  login) with lane work after the gate.

## What remains for #9178 after this report

- §4 criterion 5 is satisfied by this report; the six conversions execute under
  #16666's acceptance and will be recorded on #9178 when they land.
- §1's remaining item is the live-session evidence (criterion 3) — it needs a live
  OpenCode claim cycle; §1 criterion 2's update half is in PR #16650 (lane 0137-F).
- §5 stays an owner decision record, untouched by this audit.
