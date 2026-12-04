# FDR-0014 — C2 event pipeline: one event log, per-kind queues, threshold drain signals

- **Date:** 2026-11-30
- **Status:** accepted
- **Owner:** Fleet queue maintainers
- **Decision maker:** Drew, by the 2026-11-13 directive recorded on
  [#9570](https://github.com/developing-today/code/issues/9570) (log and store
  every event, gather per-kind queues, drain on ≥10 items or oldest ≥15 min,
  PM stack triggers Muse, triage every cron); design record merged in
  [PR #15450](https://github.com/developing-today/code/pull/15450)
  (2026-11-26).
- **Scope:** how GitHub activity becomes fleet work — the event log of
  record, per-kind queue semantics, drain thresholds and signals, and the
  cron dispositions that follow from them (C2 of the reporting-architecture
  program, #9568).
- **Supersedes:** none
- **Superseded by:** none
- **Related records:** FDR-RA-001 (reporting-architecture program,
  package-local); FDR-0007 (the drain thresholds are count caps with a
  stated reason — the directive's default and the reply-waiting kinds'
  first-item rule — so they satisfy that record's test)
- **Implementation:** design record
  [`doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`](../2026-11-26T07-52-58Z_design_c2_event_pipeline/2026-11-26T07-52-58Z_design_c2_event_pipeline.md)
  (decisions D1–D8); slice C2-S1 landed in
  [PR #15925](https://github.com/developing-today/code/pull/15925)
  (merged 2026-11-27, `pkgs/github-ci/worker/src/{derive,drain,thresholds}.ts`);
  remaining slices: C2-S2
  [#17077](https://github.com/developing-today/code/issues/17077), C2-S3
  [#17078](https://github.com/developing-today/code/issues/17078), C2-S4
  [#17079](https://github.com/developing-today/code/issues/17079).

## Context and problem

Before C2, five GitHub webhook receivers wrote to five stores and none of
them filled a per-kind queue (design record §1, verified on main
`4f99c90e`). New GitHub activity was noticed by polling: the projector
reconcile re-read issues, PRs and comments every 15 minutes, the coverage
reconcile imported tasks hourly, and about 40 repeated jobs existed only
to notice events. The "≥10 items or ≥15 min" drain rule from the
2026-11-13 directive existed only in a program note — no code implemented
a threshold drain, and two kinds that need a response (`mention`,
`pr_review`) were not received at all. Activity that arrived while the
Muse host was down had no durable, ordered home a drain could resume
from.

## Source links

- Originating issue(s): [#9570](https://github.com/developing-today/code/issues/9570)
  (C2); parent epic [#9568](https://github.com/developing-today/code/issues/9568);
  this index: [#9180](https://github.com/developing-today/code/issues/9180)
- PRs / commits: design [PR #15450](https://github.com/developing-today/code/pull/15450);
  C2-S1 [PR #15925](https://github.com/developing-today/code/pull/15925),
  merge `582d6aad15aaa95eab91973caab28642b2f95d4e`
- Queue task IDs: none (slices were lane-claimed on their issues)
- Dated ruling or other authority: Drew's directive, 2026-11-13, on #9570;
  Drew's ruling 2026-11-24 (on #9196) that design-only gates without a
  hard blocker are void — the record did not wait for the #9568 summit
- Evidence artifacts (audits, runbooks, logs): design record §1 receiver
  inventory; `doc/fleet-schedule-registry.md` (job registry the D7/D8
  triage works from; the age cron is registered there as Surface 7)

## Options considered

| Option     | What it means                                                                                                                           | Assessment                                                                                                                                                              |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A          | One event log (the fleet-queue `events` table) with the github-ci Worker as intake of record; a per-kind queue is a cursor over the log | Chosen (D1/D2). The Worker is always on and already receives every fleet repo's webhook; one copy of every event, "gathered into a queue" is a read, not a second write |
| B          | A queue table per kind, written beside the log                                                                                          | Rejected: a second write to keep consistent with the log; replay and resume semantics would have to be rebuilt per table                                                |
| C          | Keep polling reconcilers as the trigger layer                                                                                           | Rejected: 15–60 min latency, repeated full scans, and no home for kinds no receiver handled (`mention`, `pr_review`)                                                    |
| Do nothing | Leave the directive's drain rule as a program note                                                                                      | Not a real option: the directive was already given; the gap was implementation, not intent                                                                              |

## Decision

- **D1 — One event log.** The github-ci Worker
  (`pkgs/github-ci/worker`) is the intake of record and the fleet-queue
  `events` table is the log. The other receivers keep their jobs and are
  not C2 queues; no new receiver is built.
- **D2 — A queue is a cursor.** Queue `K` is the `events` rows with
  `kind = K` and `id` greater than the `agent_watermarks` key
  `drain:K`. Depth is a count over that range; oldest age reads its
  smallest `created_at`. Draining advances the cursor forward only,
  never past the high water read at drain start.
- **D3 — Kinds and thresholds.** Queued kinds: `issue_new`, `pr_open`
  (10 items or 15 min), `ci_failure`, `mention` (1 item or 5 min — kinds
  where someone is waiting on a reply), `pr_review` (10 or 15).
  `ci_failure` and `mention` are derived by the Worker at intake and
  written beside the raw event under the same delivery id. Thresholds
  live in one checked-in file (`pkgs/github-ci/worker/src/thresholds.ts`),
  read by the Worker and the drain runner; tuning a kind is a reviewed
  change, never a hand edit on a host. Log-only kinds (`push`,
  `sub_issues`, other actions) never raise a signal.
- **D4 — How a threshold wakes Muse.** On append, the Worker reads the
  kind's depth and sets `drain-due:K` at or above the count threshold,
  unless already set. A Worker cron every 5 minutes does the same for
  the age leg. A detector on the Muse host reads the `drain-due:*` keys
  and wakes Muse with the `event-drain` hook, naming the due kinds. The
  drain clears `drain-due:K` only after advancing `drain:K`; a failed
  drain leaves the signal set.
- **D5 — What a drain does.** For each event in the drained range the
  runner ensures a task minds the item via `fleet queue enqueue`,
  deduplicated per item (`gh:<repo>#<n>`, `ci:<repo>:<run_id>`,
  `mention:<comment_id>` — the issue key is shared with the coverage
  reconcile, so the two never create twin tasks), triages new issues
  through the existing route, and writes one report per drain including
  quota current and projected (the projected line says so when C4 has
  no prediction yet). The drain makes no claim, merges nothing, and
  closes nothing.
- **D6 — Topology.** Cloudflare Workers: intake, derivation, signals,
  age cron. The fleet-queue store: log, cursors, signals. PM stack:
  projection and reports; raises nothing new. Muse: woken to run the
  drain. OpenChamber/OpenCode: run the ensured tasks through the
  ordinary pick — C2 adds no dispatcher, ranking, or claim path.
- **D7/D8 — Cron triage.** Every repo-defined job carries a named
  disposition (keep / keep as backstop / to C3 / convert / retire) in
  the design record's D8 table; out-of-repo jobs are triaged from
  `doc/fleet-schedule-registry.md` the same way. A convert row retires
  only after its replacement has run one full cycle of the old
  schedule's longest period with no missed item, checked against the
  event log.

## Rationale and evidence

**Measured / sourced facts:** the design record's §1 inventory (five
receivers, no per-kind queue, no threshold code, `mention`/`pr_review`
unreceived) was verified against main `4f99c90e` on 2026-11-26. Slice
C2-S1's implementation (PR #15925) carries the §6 Worker oracles as
vitest suites: derivation for `ci_failure` and `mention`, derived rows
sharing the raw event's delivery id, depth at the count threshold
setting `drain-due:K` exactly once, the age sweep setting it for an old
item and not a fresh one, and a log-only kind setting nothing
(`test/derive.test.ts`, `test/drain.test.ts`).

**Inference:** because the log and signals live in the store the Worker
writes — not on the Muse host — host downtime delays drains but loses
no events; the first wake after recovery drains everything past each
cursor. This follows from D1/D4's placement, and is exercised by the
C2-S2 end-to-end check rather than proven by S1 alone.

## Consequences

- Behavior changes: GitHub activity for the five queued kinds now
  raises a drain signal at its threshold; `pull_request_review` has an
  intake path it did not have.
- Compatibility / migration: no schema change — `events` and
  `agent_watermarks` already exist; new keys are namespaced `drain:`
  and `drain-due:`; derived rows are additive and existing readers
  filter by kind.
- New failure modes: a standing `drain-due:K` signal whose drain keeps
  failing re-wakes Muse every detector pass (by design — the signal
  is the alarm); a wrong thresholds edit changes wake latency, which is
  why thresholds are a reviewed file, not host state.
- Monitoring and tests required: the Worker vitest suites above run in
  CI (`.github/workflows/github-ci-worker-tests.yml`); the C2-S2
  end-to-end check (#9570 acceptance box 2) is the operational proof.

## Revisit triggers

- A drain is observed creating a twin task for an item the coverage
  reconcile already minds (the shared dedupe key has failed).
- Measured wake latency or drain volume shows a threshold is wrong for
  a kind — revisit by editing the thresholds file with the measurement
  recorded, not by reopening this record.
- The fleet-queue store moves off its current home (the D1 migration),
  changing where cursors and signals live.

## Open questions

- **OQ-1 — C2-S2's end-to-end proof has not run yet.** Default: the
  S1 signals stand as implemented; the end-to-end check (test issue in
  a scratch fleet repo → events row → signal → wake → task → report)
  is slice C2-S2, [#17077](https://github.com/developing-today/code/issues/17077).
  Settled by: C2-S2 landing with its recorded end-to-end check.
