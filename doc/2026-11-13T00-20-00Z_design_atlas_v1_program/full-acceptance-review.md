# Full five-box acceptance review — task 15341 / #9091

**Judge:** fresh, independent, read-only. **Date:** 2026-12-04 (B1/B2 follow-up
pass). **Branch:** `queue/15341-metadata-followthrough`; observed head after
main-merge `3f3753feea5` (merge of `origin/main` `53f400a255b` over Metadata
checkpoint `93f9d89bc4b`; `ab539efd1cb` in history). **Verdict: APPROVE TO
MERGE** — only post-merge/main readback + §5 checklist remain before #9091
check/close. NOT false-complete: no box claimed landed before merge.

## Scope (actual diff/files + live `fleet gh`/`fleet queue`/tree reads)

`note.md` §7.1; Part C F-fold; ledger r9; program dir fixes
(`metadata-implementation-issues.md`, `receipts`, `acceptance-audit`,
`research-reconciliation`, `metadata-gap-audit`, `questions` Q10, `queue
-dependency-repair.json`). Prior audits not re-run; carry-forward rechecked only.

## Boxes

**1 — inventory: PASS.** Proto §J = 34 rows = `j-rows.md` 34 rows, ordered
names/homes match, zero unmapped; #19504 merged on `main` (`ece97fd2ffb`;
`merge-base --is-ancestor` confirms).

**2 — designs/folds: PASS (land to main).** A/C/D/E/G/H/I on `main`; B mesh +
#9094 fold present. F folded into Part C V4 (`### Atlas workstream F
incorporation`) with dated inputs; correctly retains **#9084** reference-vs-
copy/GC authority and does not claim the synthetic bench is live ("report/oracle
shape only, not live Turso/R2 latency or a provider winner"). V1→V2+ crosswalk
(ledger §2.1) maps 9 workstreams, no parallel design set. All relative links
resolve (`os.path`). Clause is branch-only → merge then read back.

**3 — granular issues: PASS (edges+queue verified; land to main).** C01
#19497/t27335, C04 #19502/t27336, C02 #19503/t27338, C03 #19505/t27339, C05
#19506/t27340, C06 #19510/t27342 all OPEN, native children of open #9095. Live
`blockedBy`/`blocking` = §7.1 table: 19497→{19502,19503,19506};
19503←{19497,19502}→{19505,19506}; 19505←{19503,19502}; 19506←{19497,19503};
19510 none. Queue: 27336/38/39/40 **blocked**, worker null, exact `blocked_deps`
(`last_observed: issue open`), 900s observed cadence (raw null), 72h TTL; C01/
C06 queued no deps. Old `blocked_deps:null` unsafe state **repaired + read back**.
`metadata-issue-receipts.json` records `queue_dependencies_verified:true` + raw
fields; `queue-dependency-repair.json` records the **no-op child**
(ses_e5dc04fde84ff) and the **external orchestrator** (asg_0eb5190a06554bffdb1d21dc56cb6de5) that did the repair. No C07 filed (#12405 closed, no
planner duplicate). Code re-verified: eight versionless writer paths at
`stage.rs:491,575,839`, `session_stage.rs:107`, `repo_docs.rs:82`,
`notes.rs:227`, `memory.rs:297`, `reports.rs:229`; repo_docs whole-`meta`
equality (`repo_docs.rs:95`) — four-mutable-adapter hazard C05 covers is real.

**4 — questions: PASS (merge Q10).** Q1–Q10 in `questions.md` (Q10 = Metadata
ownership, decided+sourced); Q1–Q9 on main via #19504; Q10 branch-only. Ledger
Box 4 and audit matrix both read **Q1–Q10**.

**5 — checklist: process only.** Ledger §3 / audit matrix say fold+receipts+audit
"not yet landed"; #9091 checklist intentionally not updated pre-merge — correct.

## B1/B2 resolution (verified this pass)

**B1 RESOLVED (issue acceptance governs; no unsupported write).** No supported
in-place verb rewrites `payload.slice.done_check`. Parent used the supported,
audited queue **meta set** on task27339; live `fleet queue meta get 27339
acceptance_contract` returns: `payload_done_check_authoritative:false`,
`effective_done_check="cargo test ... -p atlas-core --test metadata_conformance"`,
`required_fixture_cases:7`, `reject_zero_tests:true`, `source`=#19505,
`no_payload_patch_available:true`. Round-2: task **note 35** verified
authoritative — explicit `--test` command, "reports all 7 cases", issue body
governs over stale payload, packet update unavailable. Receipts C03
`done_check_authority_notes:[30,35]` + `queue-dependency-repair.json`
`task27339_done_check_payload` carry the readback; audit states source-issue/
note-30/meta govern, "never pass zero tests". Satisfies the "issue acceptance
governs" path — no requeue, claim, test edit, or unsupported write.

**B2 RESOLVED.** Ledger §3 Box 4 and audit matrix row both read **Q1–Q10**
(Q1–Q9 landed via #19504; Q10 branch). Verified on head `3f3753feea5`.

## B-closure factual correction (verified live)

#17643 CLOSED/not-planned (dup→#17640) → #17640 CLOSED (superseded) → **#14943
OPEN** (parent #14866, blocked by #14942). #14866 open; #13458 still open under
#9093. Ledger closure note + audit retain this canonical hierarchy — linked, not
refiled/reparented. Closed/superseded nodes are not live backup evidence.

## Remaining before close (process only, no gap)

**B3 — post-merge + main readback + checklist.** Merge, confirm on `origin/main`
(F-fold, ledger r9, §7.1, receipts, audit, research supplement, Q10, this
review), read back issue edges/queue (done), update #9091 checklist (Box 5),
close. No design/content gap remains.

## Cleared not-blockers

A6 #18632 / A7 #18633 → #9092 results, not #9091. F live run #13107 → #9098
evidence, #9084 preserved. B 8 open legs / D #12406 attached not refiled.
Receipts' pre-repair "five queued" phrasing superseded in place.

## Boundaries honored

Design+ticketing acceptance only — NOT A6/A7/B/C/D/F implementation. No
production/schedule/schema/backfill authorized. Queue graph repaired by the
external orchestrator `asg_0eb5190a06554bffdb1d21dc56cb6de5` (lane
`agent-next-20-local`), NOT by the no-op child; Summit owner task15341 never
claimed follow-on tasks. This judge made no Git/GitHub/queue/MCP write.

**APPROVE TO MERGE.** No box misrepresented as done early; Metadata set correct,
distinct, code-accurate; folds/crosswalk sound, no over-claim; B closure canonical.
