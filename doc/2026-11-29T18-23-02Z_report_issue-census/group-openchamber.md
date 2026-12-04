# Issue census 2026-11-29 — group openchamber (developing-today-forks/openchamber)

Assigned: 15 issues (25, 80, 81, 1437, 1438, 1450, 1642, 2153, 2498, 2650, 2760, 2761, 2765, 2766, 2767). All 15 audited firsthand (live body + comments read per issue; live state re-verified by bulk REST pull immediately before edits and again after).

Concurrency note (important): this group was census-passed in parallel by two other lanes the same day — lane CEN-X02 (~14:30–14:33Z, verdict comments + removal of `status/needs-triage` on #2761/#2765/#2766 and the label set on #2767) and a Felix census pass (~14:54–14:55Z, verdict comments + status corrections on #25/#1437/#1450, `kind/bug` on #2761/#2765/#2766, `kind/chore` on #2153, `status/triaged` on #80, and a priority raise on #2760). This pass (the assigned group pass; comments titled `Issue census — 2026-11-29`, posted 14:56–15:42Z) audited everything independently, applied the remaining fixes listed per issue below, and did not duplicate the parallel passes' fixes. A service restart mid-run wiped /tmp scratch; all work was re-verified live afterwards. `fleet gh` suffered repeated GraphQL context-deadline timeouts under fleet-wide census load; every failed write was retried and confirmed (final bulk pull, 15:47Z, all 15 OPEN with the label sets below).

Cross-cutting strength: every one of the 15 issues already had a concrete `## Acceptance criteria` section — AC appended: 0. No title changes. No priority changes made by this pass.

## #25 — Handoff: release and live-validate the openchamber fork's work since v2.2.0 as an orchestrator using subagents

- Verdict: edited
- Gaps: no status/_/queue/_/work/* lifecycle label (only legacy `needs-validation`); no app/_/area/_ label.
- Strengths: exemplary handoff body (Goal, verified Current state, Read first, Where to start, Traps, Not verified, AC); blockers recorded in body under "Decisions and human actions".
- Actions: labels + `status/blocked`, `area/infra`. AC appended: no. Priority: high kept.
- Blocker recorded: release half superseded (v2.3.3, 2026-10-21); validation half waits on Drew — release version, publish go-ahead, unsigned local build on Drew's Mac vs Apple signing secrets. Already `user/escalated`.
- Needs Drew: YES — those decisions are his (already escalated of record).

## #80 — Anti-slop lint backlog: 9,498 findings in 1,086 files, tracked by phase

- Verdict: edited
- Gaps: no lifecycle label on an otherwise well-classified epic. No app/area — acceptable (spans ui/web/vscode/electron/sdk).
- Strengths: measured baseline per package, phases cheapest-first, anti-gaming rule, AC present; work routed to phase issues #1437/#1438/#1439.
- Actions: labels + `status/in-progress` (the Felix pass also added `status/triaged`). AC appended: no. Priority: low kept.
- Blocker: none for the epic itself (phase 1's push-rights blocker lives on #1437).

## #81 — Upgrade without dropped sessions: supervisor that owns the listener and the managed OpenCode children

- Verdict: verified-complete
- Gaps: none material. `status/parked` + `queue/parked` were flagged stale 2026-11-24 but kept by two later triages and both parallel census passes as consistent with the remaining manual prerequisite — left as-is.
- Strengths: design decision recorded (Drew, 2026-11-09, extend self-handoff); all four stages landed (PR #2491, PR #2496); AC present.
- Actions: none. Priority: normal kept.
- Blocker recorded: sole remainder is design §6 item 5 — verify real systemd `MainPID` after a live handoff; needs an interactive user systemd session; not queue-workable.

## #1437 — Anti-slop phase 1: ~499 mechanical findings

- Verdict: verified-complete (needed fix applied by the parallel Felix pass and verified by this pass)
- Gaps: contradictory lifecycle labels — `status/in-progress` alongside `status/parked` + `queue/parked` (at this pass's 14:45Z live read).
- Strengths: re-measured per-rule counts vs baseline, rules of the pass, parent epic #80 named, AC present.
- Actions (this pass): none needed by the time of its edits — the Felix pass removed the stale `status/in-progress` at ~14:55Z and this pass verified the removal live (final labels: `status/parked`, `queue/parked`, `work/assigned`). AC appended: no. Priority: low kept.
- Blocker recorded: batch 1 (3 files, 8 findings) fixed and verified locally, but `git push` is denied (403) for the fleet bot identity — six attempts; a verified patch waits for a push-capable lane.

## #1438 — Anti-slop phase 2: ~1,799 owner-type findings

- Verdict: verified-complete (needed fix applied by a parallel pass and verified by this pass)
- Gaps: no lifecycle label at the 14:45Z live read, despite active work that day (batch G PR #2755 and batch H PR #2763 merged 2026-11-29; next batch claimed by lane 0647-L16).
- Strengths: re-measured five-rule counts, one-module-at-a-time scoping, parent epic #80 named, AC present.
- Actions (this pass): none needed — `status/in-progress` was added during the parallel census passes; verified present in the final pull. AC appended: no. Priority: low kept.
- Blocker: none.

## #1450 — main CI failure: .github/workflows/jules-daily-upstream-sync.yml (run 41633212191)

- Verdict: edited
- Gaps: no effort/_; no app/_/area/*; lifecycle label did not reflect the blocked state documented in comments.
- Strengths: full run evidence (run link, SHA, failed job, log excerpt with the exact staging-archive error), prior track #1346 distinguished, AC with two resolution paths (repair, or retire with the Jules retirement, code #5098).
- Actions: labels + `area/ci`, `effort/s` (the Felix pass had already added `status/blocked`). AC appended: no. Priority: high kept.
- Blocker recorded: body's original staging-archive failure is superseded — live failure is the shared pm-dispatch 502 family; dependency developing-today/code #6992 still open; no scheduled Jules sync run succeeded 2026-11-24..29.

## #1642 — main CI failure: .github/workflows/agents.yml (run 41997940196)

- Verdict: edited
- Gaps: no app/_/area/_ label; the rest of the minimum set was complete.
- Strengths: precise diagnosis (pm-dispatch POST /v1/sessions HTTP 502), prior track #1506 distinguished, recurrence dedupe discipline, AC present.
- Actions: labels + `area/ci`. AC appended: no. Priority: high kept.
- Blocker recorded: shared pm-dispatch 502 family — dependency developing-today/code #6992; sibling tracker developing-today-forks/opencode #2638.

## #2153 — Epic: OpenCode platform

- Verdict: edited
- Gaps: no lifecycle label. No kind/_/source/_ — for an epic tracker `meta/epic` + `epic/opencode-platform` carry the classification (the Felix pass added `kind/chore`); no kind was forced by this pass.
- Strengths: clear goal; child register reconciled 2026-11-27 (task 25009, no unparented open epic-labelled issue); open children #21, #25, #81, #384 worked under their own issues; AC present.
- Actions: labels + `status/in-progress`. AC appended: no. Priority: normal kept.
- Blocker: none of its own.

## #2498 — Model pool settings: follow-ups after the rebuild

- Verdict: verified-complete
- Gaps: none. Complete label set; AC present (generic intake wording, adequate — the numbered body items carry the specifics).
- Strengths: merged work linked (#2469, #2486, #2489, #2492, #2493, #2497); each follow-up numbered with cause, evidence, options. Per-item state verified by the CEN-X02 pass: item 3 landed (PR #2557), item 5b no-longer-reproducible with harness evidence, items 2 and 4 still owed.
- Actions: none. Priority: normal kept.
- Blocker recorded: item 1 is a product decision for Drew (retry-with-member-once and keep the session on the pool — the author's recorded recommendation — vs current behaviour; original ask in #2126). Items 2 and 4 wait on a live app / the installed-OpenCode pin bump.
- Needs Drew: YES — item 1 product decision.

## #2650 — [main-ci] opencode-update browser markdown table fixture not ready

- Verdict: edited
- Gaps: no lifecycle label; no source/_; no app/_/area/*.
- Strengths: exact failure evidence (run 45664159380, `Fixture not ready` timeout, 47/48 passing), the pm-dispatch 530/1033 incident correctly distinguished from the root cause, #2577 not conflated, AC present. The fixture defect is fixed and verified on current main (PR #2653, PR #2666, PR #2668; focused test ~9.5s).
- Actions: labels + `status/in-progress`, `area/ci`, `source/ci-watch` (first attempt hit a gateway timeout; retry confirmed rc=0 and the final pull shows all three). AC appended: no. Priority: normal kept.
- Blocker recorded: only the final confirmation remains — a fully green opencode-update run on current main; fresh verification run 46264093289 dispatched 2026-11-29 by lane 0647-L04 after blocker #2679 was cleared via PR #2754.

## #2760 — fix(web): Linear temp files are created non-exclusively at a predictable path — a planted symlink is followed

- Verdict: edited
- Gaps (at this pass's live read): no kind/* label; no effort/* label.
- Strengths: firsthand file:line evidence for all three Linear writers, dedupe recorded, credential stakes named (`linear-auth.json` holds live Linear OAuth tokens), AC present; triage (task 26404) re-confirmed the defect on current main; fix vehicle PR #2768 in flight (a Felix lane note at 15:00Z also records PR #2775 for the same writers — the lanes' stand-down protocol applies).
- Actions: labels + `effort/s` (first attempt hit a gateway timeout; retry confirmed). `kind/security` and the priority raise were applied by the Felix pass. AC appended: no.
- Priority: normal → high — ONE-band move made by the parallel Felix census pass (its comment records applying the priority correction); this pass concurred on the record (payload is live OAuth tokens, matching sibling batch issues at high). Not a two-band move.

## #2761 — fix(web): nine more store writers create temp files non-exclusively at predictable paths

- Verdict: edited
- Gaps: after CEN-X02 removed `status/needs-triage` (claimed + intake-reviewed), no lifecycle label replaced it; no source/_; no work/_ holder despite two recorded Felix lane claims (0640-I filed/claimed, 0640-K claimed later).
- Strengths: nine write sites at file:line, two checked-and-excluded files named with reasons, credential-bearing stores identified (quota credentials, GitHub settings), AC present.
- Actions: labels + `status/in-progress`, `work/self-assigned`, `source/sweep`. AC appended: no. Priority: high kept.
- Blocker: none.

## #2765 — fix(web): eleven more store writers create temp files non-exclusively at predictable paths

- Verdict: edited
- Gaps: no lifecycle label after the `status/needs-triage` removal; no source/*.
- Strengths: eleven sites at file:line, already-exclusive sites named as checked-and-excluded, highest-stakes site identified (`workflows/runtime.ts` persists saved workflow scripts), AC present. Implemented today by lane 0640-H; verification was running at last record.
- Actions: labels + `status/in-progress`, `source/sweep`. AC appended: no. Priority: high kept.
- Blocker: none.

## #2766 — fix(web): guests module and editor-save writers create temp files non-exclusively at predictable paths

- Verdict: edited
- Gaps: no lifecycle label; no source/*.
- Strengths: five writers at file:line, checked-and-excluded modules named, behaviour-preservation requirements explicit (editor-save chmod, auth-store write lock/sequence), planted-symlink test oracle per writer, AC present. Claimed today by Felix lane 0640-I (a lane note at 15:02Z records PR #2776 implementing three of the writers).
- Actions: labels + `status/in-progress`, `work/self-assigned`, `source/sweep`. AC appended: no. Priority: high kept (guest auth store is credential material).
- Blocker: none.

## #2767 — fix(web): appearance writers can write through planted symlinks

- Verdict: edited
- Gaps: at enumeration this issue had NO labels at all; the kind/priority/app/effort set was added by the CEN-X02 pass, but no lifecycle or source label existed at this pass's live read.
- Strengths: both appearance writers verified in full (project-icon staging temp; provider-logo direct write with no temp at all), preservation scope explicit (#2512 ordering, logo settings-write rollback), AC present. Claim collision today resolved cleanly (lane 0640-W stood down to 0640-I).
- Actions: labels + `status/in-progress`, `work/self-assigned`, `source/sweep`. AC appended: no. Priority: high kept.
- Blocker: none.

## TOTALS

- assigned: 15
- audited: 15
- edited: 11 (25, 80, 1450, 1642, 2153, 2650, 2760, 2761, 2765, 2766, 2767 — label edits by this pass, each rc=0 and confirmed in the final live pull)
- verified_complete: 4 (81, 2498 — no changes needed; 1437, 1438 — the one needed label fix on each was applied by the parallel Felix census pass and verified live by this pass, so this pass made no edit)
- not_edited: 0
- closed_since_enumeration: 0 (all 15 confirmed OPEN in the final pull)
- labels_added_count: 22 (by this pass: 25×2, 80×1, 1450×2, 1642×1, 2153×1, 2650×3, 2760×1, 2761×3, 2765×2, 2766×3, 2767×3; labels_removed by this pass: 0)
- ac_appended_count: 0 (all 15 already had a concrete `## Acceptance criteria` section)
- blockers_recorded_count: 7 (25, 81, 1437, 1450, 1642, 2498, 2650 — each stated in this pass's census comment)
- reprioritizations: none by this pass. One one-band move by the parallel Felix pass, concurred with and recorded by this pass: #2760 priority/normal → priority/high (payload is live Linear OAuth tokens, matching its sibling batch issues). No two-band-or-larger moves by anyone.
- stopped_early: n (completed all 15; two gateway-timeout write failures — #2650 edit+comment, #2760 edit — were retried to rc=0 and verified in the final pull)
