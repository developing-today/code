# Port boundary: `pr-diff-review` pair to OpenCode

**Date:** 2026-12-02

**Tracking issue:** [#15343](https://github.com/developing-today/code/issues/15343)

**Programme gate:** [#2174](https://github.com/developing-today/code/issues/2174)

**Source inventory:** [Muse to OpenCode cron wrapper inventory](../2026-11-26T02-43-19Z_inventory_cron-wrappers-opencode-migration/2026-11-26T02-43-19Z_inventory_cron-wrappers-opencode-migration.md), row 9

**Stage B record:** [#2313](https://github.com/developing-today/code/issues/2313), Stage B apply note

## Intent

Define the review work that can move to OpenCode while preserving the live judgment and merge controls added to the two-hour `pr-diff-review` pair under review-loop Stage B. This is a port boundary only. It does not change either live schedule or begin the parallel pilot.

## Proposed ownership

| Work                                 | OpenCode scheduled session                                                                                                                               | Claude review job / owning lane                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Read the PR diff and prepare a draft | Draft a concise summary and candidate findings. Each finding names the changed path and line range, explains impact, and links its evidence in the diff. | Spot-check the draft against the full diff, correct omissions or false positives, and decide what is ready to publish.                                                                                                                                                                                                                                                 |
| Publish review findings              | No direct PR comments, review verdicts, labels, issue creation, queue packets, merges, or closes.                                                        | Publish the checked findings using the current review runbook.                                                                                                                                                                                                                                                                                                         |
| Stage B for an epic #2055 PR         | Supply draft analysis only. It does not issue a live Stage B verdict.                                                                                    | Retain the live verdict vocabulary and actions: `accept`, `accept-with-followups`, `second-pass`, or `reject`; retain review labels and second-pass packet creation. On `accept`, the verdict authorizes merge under the standing criteria; the owning lane or shepherd performs the merge. On `reject`, the Claude-owned flow closes the PR as its charter specifies. |
| PRs outside epic #2055               | Supply draft analysis only.                                                                                                                              | Keep the current review path and decide whether the checked finding warrants a PR note or a tracked issue. Stage B actions do not apply.                                                                                                                                                                                                                               |

The table deliberately preserves the Stage B split recorded in #2313: its charter application covers #2055 PRs, and the review job does not perform the merge itself. The OpenCode draft is advisory until Claude has checked it against the source diff.

## Parallel pilot and cutover

Keep both Muse jobs active while the OpenCode drafts run beside them. Compare coverage of the same PR set, record any review gaps, and measure the OpenCode run's token use against the inventory's approximately 50M/day estimate. Do not reduce or retire either Muse schedule based on a single clean draft cycle.

The #2174 wave gate remains in force: gaps 1–4 must be closed and demonstrated on one 48-hour pilot with per-run history, token accounting, and watchdog coverage. The 2026-11-29 record still rates that pilot no-go; #2072 remains open and gap 4 lacks a closing residency confirmation. A parallel review cycle starts only after that gate is recorded as passed.

If an OpenCode draft is missing, late, or cannot be checked against the diff, Claude continues the existing review path for that PR. The existing pair remains the coverage fallback throughout the pilot.

## Evidence limits

The source inventory states that its seat could not read the primary seat's live scheduler or the laptop's OpenChamber store. Before any schedule change, the rollout lane must read both current job bodies and confirm the current enabled state and cadence; this document relies on the recorded inventory and the #2313 Stage B application record for the proposed boundary.

## Verified when

Criterion 2 of #15343 is satisfied when this record is merged and linked from that issue: it explicitly assigns draft preparation to OpenCode, spot-check and publication to Claude, and Stage B verdict/merge-authorization/reject-close duties to the Claude-owned flow. The later parallel-pilot, measurement, and cutover criteria remain unchecked until the #2174 gate passes and the pilot evidence is recorded.
