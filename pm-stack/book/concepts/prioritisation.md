# Prioritisation: how order is decided and recorded

## The rule

Priority is recorded in several places. The records do not agree automatically. The `/conflicts` page exists in part because of that fact: it lists every live source disagreement with both values and the disagreement's age. No single field in this stack is "the priority". Each record below governs the surface that reads it.

The canonical statement of the model — the axes, the band↔profile mapping, who may set what — is `doc/agents/priority-model.md`. This chapter describes where the model runs in the PM stack; where this chapter and that document disagree, the model document wins and this chapter gets fixed.

## The three axes (summary of the canonical model)

The model keeps three questions separate:

1. **Importance** — how much the work matters. Set by Drew, or by an agent recording evidence on the issue. Never derived from urgency. In the queue contract it is a nullable, non-numeric assessment; null means _unassessed_, never zero.
2. **Urgency** — how soon it must move. This is the one axis the queue stores: a task's integer `priority` is its intrinsic urgency under the `fleet.queue` v1 profile (§1).
3. **Effective pressure** — what the situation does to an item right now: intrinsic urgency adjusted by hard-dependency position, verified deadlines, and temporary opportunity boosts. Pressure is derived, never stored as truth and never written back over intrinsic urgency. Only hard dependency edges transmit it, and inheritance alone never produces critical (10) or expedite (15).

## 1. Fleet queue priority: execution order

Queue tasks carry a numeric `priority` — the stored urgency. The claimant and the console board take tasks in priority-then-age order: `ORDER BY (priority IS NULL), priority ASC, created_at ASC` (`console/src/work.ts` `board()`). A NULL priority means _untriaged_ and sorts last; nothing in the read path may invent a value for it. (The aggregator's queue projection currently fabricates `0` for NULL rows — a filed defect, #16860, not the contract.)

The stored scale is the **`fleet.queue` v1 profile** (`pkgs/fleet/crates/fleet-queue/src/work/priority.rs`): nine exact steps, lower = sooner, mapped to GitHub bands **by name, never by arithmetic**, and never snapped to a neighbour:

| Value | Name                            | GitHub projection   |
| ----- | ------------------------------- | ------------------- |
| 10    | critical                        | `priority/critical` |
| 15    | expedite (ratified band, #7030) | `expedite`          |
| 20    | high                            | `priority/high`     |
| 25    | next-up (ratified band, #7030)  | `next-up`           |
| 30    | (unnamed step)                  | —                   |
| 40    | normal — the profile default    | `priority/normal`   |
| 50    | (unnamed step)                  | —                   |
| 70    | low                             | `priority/low`      |
| 90    | (unnamed step)                  | —                   |

Label → value happens at enqueue: a payload labelled `expedite` stores 15 and `next-up` stores 25, overriding the packet's stated value. Removing the last priority label does not change a stored value; it raises a triage need on the item.

**Reprioritize and the label write-back.** The queue's `reprioritize` verb changes a task's stored value and projects it back to GitHub: the verb writes the derived category into `reprioritize_sync_outbox`, and the broker (`queue_broker.rs`) applies it by removing the other `priority/*` labels and adding the mapped one. This write-back is the path that keeps the issue record and the queue record in agreement — and it is currently defective in exactly the place the ratified bands live: `resolve_priority` accepts only the 7-point scale `[10, 20, 30, 40, 50, 70, 90]`, so 15 and 25 can never be set through the verb, and reprioritizing a task stored at 15 rewrites its GitHub projection to `priority/high`, erasing the expedite band (filed as #16857; fix in flight). Until that lands, the write-back statements above describe the mechanism, with the 15/25 round-trip known-broken.

**Historical: the 2026-11-12 programme→band mapping.** The 2026-11-12 reprioritisation scheme (`pm-stack/design-reprioritization-2026-11-12.md`) mapped programmes to bands — P1–P3 at band 20, P4–P6 at band 30, P7–P9 at band 40 — and recorded the re-banding as applied on 2026-11-12 by the queue lane. Traced against current code for this chapter (2026-11-29): **no code implements a programme→band mapping**. Packets state their priority values directly, and no queue or console path derives a value from a programme number. The mapping is a historical one-off re-banding, not a running system, and is recorded here only so nobody re-derives it as live behaviour.

The console writes stored values directly: `PRIORITY_SCALE = [10, 15, 20, 25, 30, 40, 50, 70, 90]` in `console/src/ops.ts` — the full profile step set since the #16858 fix landed — and `Ops.setTaskPriority` validates against that scale. An owner prompt submitted from the console takes the top band, 10 (`promptPacket` in `console/src/work.ts`).

## 2. Issue rank labels: the ranked-issues view and console filing

The console's ranked-issues view orders open issues by rank label. The ranks are `RANKS = [expedite, priority/critical, now, priority/high, next]`, with `RANK_PRIORITY` mapping each rank to the profile value of its band (`console/src/ops.ts`): expedite 15, priority/critical 10, now 20, priority/high 20, next 25, and an unranked item 40. `Ops.priorities()` searches open issues carrying any rank label and sorts by rank, then by issue number.

`Ops.setRank()` writes in a fixed order: it adds the new rank label first, then removes the other rank labels. A failure mid-write never leaves an issue rankless.

Intake assigns ranks by kind. The route table in `console/src/plan.ts` (`ROUTES`) gives each intake kind its labels and its rank. A note, bug, or change submitted through console intake files a GitHub issue with the route's labels and rank, and enqueues a queue packet in the same action at `RANK_PRIORITY[rank]`: `triage.enqueue` for a new item, `prompt.enqueue` once an issue exists. New work enters the portfolio record and the execution queue together, with the rank from the route table.

**Vocabulary resolution (landed with the #16858 fix):** the rank label stays `next`, and the band it files under is next-up (25); `now` is an Org Project gate, not a band, and files at high (20); an unranked item files at 40, the profile default. Before that fix, `RANK_PRIORITY` filed expedite at 10 (tied with critical) and next at 30 — the drift this chapter's rewrite was filed over (#16864).

## 3. The intake ladder: `fleet agent next` and the shortlist

Work enters agent hands through the fleet intake ladder, not through the console. `fleet agent next` draws in rung order, and its priority rung scans issues by label in this order (`pkgs/fleet/crates/fleet-agent/src/next.rs`, `shortlist.rs` `rank_of`):

| Ladder rank | Label                          |
| ----------- | ------------------------------ |
| 0           | `expedite`                     |
| 1           | `priority/critical`            |
| 2           | `now`                          |
| 3           | `priority/high`                |
| 4           | `next`                         |
| 5           | `priority/normal`              |
| 6           | unranked (incl. legacy labels) |

The loop's fallback shortlist (`next-issues.json`) re-ranks the same pool: expedite → next-up → priority band → smaller effort → recency. The ladder is an intake mechanism, not an axis: it orders the draw, it does not change any item's band or stored value. Known defect (filed as #16863, fix claimed): the priority rung's label list stops at `next`, so `priority/low` — and in the rung itself `priority/normal` — are never drawn by that rung, and legacy `priority/medium` / `priority/very-high` fall into rank 6 silently instead of being re-judged (medium → normal, very-high → high, per the canonical model).

## 4. Needs-user answering priority: its own local axis

Questions waiting on Drew carry a **user-set integer 1–5** on `push_item_stages` — the needs-user answering priority. The answer queue sorts by it ascending, with `blocked_by_count` descending as the secondary key. It is a local pm-stack axis for ordering Drew's answer queue; it is not the queue scale and does not convert to or from it. The `blocked_by_count` term is the only running analogue of pressure inheritance in the stack: an item blocking more work answers sooner, without its band or stored urgency changing.

## 5. Project fields: portfolio intent

Project #4 carries Horizon, Status, and Area per item, and effort weights carry progress (see [The roadmap hierarchy: initiatives, projects, epics, aggregators](roadmap-hierarchy.md)). These fields record intent. They do not set execution order; the queue bands in §1 do.

The Project has a single writer: the orchestrator. The standing rule in `pm-stack/README.md` states it exactly: "Agents and the dashboard do not edit Project fields directly; the aggregator reads the pool through the fleet feed." A dashboard status change is therefore a request, not a write. The dashboard records a `status-request` action; the orchestration pass consumes it, performs the write, and reports back through `POST /api/actions/result`. The item's next published tier entry carries the acknowledgement.

The console is the exception path, and the exception is narrow (D4). The console writes labels and comments through `gh` and queue actions through the queue broker: rank changes (`setRank`), issue comments, queue verbs, and the hands-done label removal. Every console action is audit-logged before execution. The aggregator service itself never writes labels back; its header in `aggregator/src/needs-drew.ts` states that the aggregator never writes labels and names the orchestrator as label writer. Both statements are true at different scopes: the aggregator service writes no labels; the PM stack does, through the console (D4) — and the queue broker does, through the reprioritize write-back (§1). Project fields and issue labels are different records, and this book keeps them separate.

## 6. Dashboard actions: recorded overrides

`POST /api/actions` carries two priority-relevant action kinds:

- `triage` answers: acknowledge, snooze, escalate, de-escalate, answer, delegate, dismiss. Escalate and de-escalate are tier overrides, and the reason is recorded with the override. Snooze suppresses an item until a named time and renders on the item as "snoozed by you".
- `status-request`: the request path from §5.

Consumers poll `GET /api/actions.json?state=new` and return outcomes through `POST /api/actions/result` with outcome `applied` or `rejected`, the applying run, and a note.

## 7. The decision ledger

Decisions are recorded in a ledger, separate from all the records above. `pm-stack/decisions-ledger-system.md` (2026-11-11) defines the ledger that decision sets mirror. A decision set groups ledger items; an answer, defer, or request-info on a set records a resolution in the decisions store, and the dropped-thread catcher applies resolutions to the Muse-side decisions ledger per question. A consequence that changes Project state does not write through the dashboard; it becomes a `status-request` action under §6. The full answer flow is in [Question sets and the answer-back flow](questions-and-answers.md).

## 8. Quota-side proposals

The `/quota` surface carries an adjacent mechanism: pool and route guidance, forecasts, and reweight proposals in `aggregator/src/quota-guidance*.ts`, `quota-forecast*.ts`, and `quota-reweight*.ts`, with `scripts/quota-reweight-proposals.ts` and `scripts/quota-weekly-review.ts`. These are proposals recorded as records and pull requests. They do not reprioritise silently. Detail beyond this pointer is UNVERIFIED in the survey this chapter rests on; the surfaces themselves are described in [Health, quota and usage surfaces](health-surfaces.md), and quota figures live in the LLM-plans chapters, not here.

## Implementation status (snapshot 2026-11-29)

Honest state, mirroring the canonical model's status section:

- **Live today:** one stored integer per queue task on the `fleet.queue` v1 profile; claim order `(priority IS NULL), priority ASC, created_at ASC`; the label-band override at enqueue (15/25); the intake ladder and shortlist order (§3); needs-user 1–5 (§4).
- **Landed as a pure contract, not yet wired into the broker:** the v1 profile's typed contract, the protected-write gate for Drew's expedite set, aging / boost / hysteresis evaluation, and priority explanations (`work/priority.rs`).
- **Not implemented:** dependency-pressure derivation (until it lands, pressure is agent judgement recorded on the issue); peer rank in the live claim.
- **Known defects filed 2026-11-29:** the console filed expedite at 10 and next at 30 — **fixed** (#16858, landed 2026-11-29). Still in flight: reprioritize cannot set 15/25 and its write-back erases expedite/next-up (#16857); off-scale input has three contracts at three boundaries (#16859); the aggregator fabricates priority 0 for untriaged tasks and its Today ranks drop critical (#16860); the `agent next` priority rung cannot draw `priority/low` (#16863).

## Design record

Four design documents frame this chapter: `design-register-2026-11-11.md` (the register of PM designs), `design-tracking-manifest-2026-11-11.md`, `lineage-manifest-2026-11-12.md` (the lineage each piece descends from), and `design-reprioritization-2026-11-12.md` (the historical scheme in §1). The canonical model is `doc/agents/priority-model.md`. Where a design document and the code disagree, this book follows the code and cites the disagreement by number.

Sources. Survey `roadmap.md` §§3–4; survey `disagreements.md` D4; `doc/agents/priority-model.md` (2026-11-29); code at `developing-today/code` main as cited inline, re-verified 2026-11-29 for §§1–3.
