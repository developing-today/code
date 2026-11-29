# Issue census 2026-11-29 — group hatch (dezren39/hatch)

Repo label-set note: live label list (verified 2026-11-29 via `fleet gh label list`) contains ONLY the GitHub default labels (bug, documentation, duplicate, enhancement, good first issue, help wanted, invalid, question, wontfix) plus `design` and `epic/*` (epic/design-register, epic/fleet-orchestration, epic/opencode-platform, epic/storage). The fleet taxonomy families kind/_, priority/_, status/_, effort/_, queue/_, work/_, app/_, area/_, source/_, roadmap/_, meta/_, review/_, user/* do NOT exist in this repo. Per task instruction, those families are noted as differing rather than forced/coin-created wholesale; audits below assess labelling against the labels this repo actually uses (bug/documentation/enhancement/question/design/epic/_), and priority is assessed in prose in the census comment where no priority/_ label exists to change.

## #1 — Repo hygiene: history & tip cleanup notes (low priority, measured 2026-10-31)

- Verdict: not-edited (concrete reason: edit attempt failed and its outcome could not be verified — see Actions)
- State: OPEN (verified live 2026-11-29 via `fleet gh issue view 1`)
- Gaps: no labels at all; no `## Acceptance criteria` section; no comments. Fleet taxonomy families (kind/_/priority/_/status/_/effort/_) do not exist in this repo (see repo note above), so labelling was assessed against the repo's actual label set.
- Strengths: body is a complete, self-contained record — measured snapshot (181 commits, ~105.4 MB pack / 100 MB tip, 1.5 GB local clone with 1.13 GiB loose objects), explicit verdict (no history rewrite) with reasoning, standing forward-hygiene rules, and a named re-run trigger (quarterly, or main pack >~250 MB). Priority is unambiguous in prose: low priority, documentation only, no action needed — that matches priority/low in substance; no priority/* label exists in this repo to apply.
- Blockers: none in fact. The optional local `git gc` (~1.3 GB reclaimable) is deferred by Drew's choice (2026-10-31), recorded in the body — a deferral, not a blocker.
- Actions attempted: prepared full body (original verbatim + appended `## Acceptance criteria` with 4 checkable criteria derived from the issue's own ask) at /tmp/census-hatch/body1.md and ran `fleet gh issue edit 1 --add-label documentation --body-file ...`. The edit returned `Post "https://api.github.com/graphql": context deadline exceeded` (exit 1). A follow-up verification read (`fleet gh issue view 1 --json labels,body`) produced no output and was killed (SIGTERM) after ~250 s. Therefore: labels added — UNVERIFIED (documentation was requested, application unknown); AC appended — UNVERIFIED; priority change — none (no priority/* family in this repo); title change — none; census comment — NOT posted (fleet gh failing; see stopping point below).

## Issues #8, #9, #10, #11, #13, #27, #30, #33

- Verdict (each): not-edited (concrete reason: not audited — census stopped early on repeated `fleet gh` failures before these issues could be fetched live; snapshot data in the group file was not treated as a substitute for the required live re-verification)
- No edits, no comments were made on any of these.

## TOTALS

- assigned: 9 (#1, #8, #9, #10, #11, #13, #27, #30, #33)
- audited: 1 (#1, fully fetched live + comments skimmed — comments list was empty)
- edited: 0 confirmed (1 edit attempted on #1, outcome unverified due to `fleet gh` timeouts)
- verified_complete: 0
- not_edited: 9 (#1: edit attempted but unverifiable after `fleet gh` GraphQL deadline + verification-read failure; #8/#9/#10/#11/#13/#27/#30/#33: not reached — stopped early)
- closed_since_enumeration: 0 confirmed (only #1's live state was verified: OPEN)
- labels_added_count: 0 confirmed (1 requested on #1 — `documentation` — application unverified)
- ac_appended_count: 0 confirmed (1 prepared and submitted on #1, application unverified)
- blockers_recorded_count: 0 (#1 has no blocker; its `git gc` item is a recorded deferral by Drew)
- reprioritizations: none (this repo has no priority/* labels; #1's prose priority/low was assessed as correct in substance)
- two_band_or_larger_priority_moves: none
- stopped_early: y — `fleet gh` failed repeatedly: the #1 edit returned a GraphQL context-deadline error and the immediate verification read hung ~250 s and was SIGTERM-killed with no output. Per task safety rules, writes/reads were stopped rather than retried in a loop. Resume point: re-verify #1's labels/body first (was `documentation` applied? was the AC section appended?), post its census comment, then audit #8 onward in number order.

---

# WAVE 2 — 2026-11-29 (re-verification + completion pass)

Repo label-set update since wave 1: the live label list now ALSO contains `accessibility` and the `priority/*` family (priority/critical, priority/high, priority/normal, priority/low). Every issue in this group now carries a priority/* label whose value matches the prose priority the parallel census lanes assessed. The Xaltha/Felix census comments on these issues say "this repo has no priority/* labels" — that was true when they wrote it / is now stale; the labels exist and are correct, so no reprioritization was needed from wave 2.

Parallel-lane coverage found on arrival: every issue in the group already carried at least one 2026-11-29 census note (Xaltha seat + Felix on #1/#8/#9/#10/#11/#13/#27/#30; Felix only on #33). Per instructions, wave 2 did NOT duplicate those verdicts — it re-verified live state (state, body, labels, comments) firsthand for all 9 and applied only residual fixes.

## #1 — Repo hygiene: history & tip cleanup notes

- Wave 1 edit resolution: **PARTIALLY landed.** Live re-read (wave 2, before any edit): labels = `documentation`, `priority/low` — the `documentation` label LANDED. Body = original text verbatim with NO `## Acceptance criteria` section — the AC append did NOT land.
- Gaps (residual): missing AC section only.
- Strengths: as wave 1 recorded — complete measured record, explicit no-rewrite verdict, standing hygiene rules, low priority correct in prose and now also as `priority/low` label.
- Blockers: none; optional local `git gc` is a recorded deferral by Drew (2026-10-31), not a blocker.
- Actions (wave 2): appended `## Acceptance criteria` (4 criteria derived from the issue's own ask; original body preserved verbatim — verified by diff before posting and by re-read after: `hasAC: true`, labels unchanged). Did NOT re-apply the label (no double-apply). Posted ONE wave-2 comment (https://github.com/dezren39/hatch/issues/1#issuecomment-7259535102) recording the wave-1 resolution and the residual fix, explicitly not duplicating the two existing census verdicts.
- Priority change: none.

## #8 — Nix persistence design (shipped — tracking home)

- State: OPEN. Labels: design, epic/design-register, epic/storage, priority/low — sane, complete.
- Gaps: no literal `## Acceptance criteria` heading; in-substance equivalent present (Status: shipped/completed 2026-09-29 + verification narrative + living-doc pointer). No residual fix applied — both parallel lanes left the body untouched and wave 2 concurs for a completed tracking-home record.
- Strengths: complete design record (constraints, disproven bind-mount, proven tarball restore, final symlink+shim design), register pointer (code design register entry X1).
- Blockers: none recorded and none in fact; sole residue is a Drew-answer on the optional `allow-symlinked-store` swap — already stated in the body.
- Actions: verified live (body + labels + comments); no edits, no duplicate comment.
- Priority: low — correct, unchanged.

## #9 — Sol's six-point nix simplification plan (shipped — tracking home)

- State: OPEN. Labels: design, epic/design-register, epic/storage, priority/low — sane.
- Gaps: no literal AC heading; in-substance equivalent present (implementation COMPLETE same day, verified, commit 9729491, documented reversal on point 1). No residual fix.
- Strengths: complete record incl. Drew's approval quote, verification results, register entry X2.
- Blockers: none.
- Actions: verified live; no edits, no duplicate comment.
- Priority: low — correct, unchanged.

## #10 — Comprehensive environment knowledge base (shipped — tracking home)

- State: OPEN. Labels: design, epic/design-register, priority/low — sane. (Noted: siblings #8/#9 also carry epic/storage; #10 is a knowledge-base build-out, not storage work — absence assessed as correct, not a gap.)
- Gaps: no literal AC heading; in-substance equivalent present (delivered same morning, 7 docs, commit 57efbb6). No residual fix.
- Strengths: complete record, register entry X4; cleanup candidates (`.nix-portable/` 887M, `tools/nix-portable/` 65M) explicitly recorded as NOT deleted pending Drew's word.
- Blockers: none; the deletion decision is Drew's and is recorded in the body.
- Actions: verified live; no edits, no duplicate comment.
- Priority: low — correct, unchanged.

## #11 — OpenCode server on the sandbox (shipped — tracking home)

- State: OPEN. Labels: design, epic/design-register, epic/opencode-platform, priority/low — sane.
- Gaps: no literal AC heading; in-substance equivalent present (shipped-then-superseded status, end-to-end verification, supersession pointer to register F3.2). No residual fix.
- Strengths: complete record; build-time loose end (only 3 Cloudflare providers credentialed) recorded and noted moot after consolidation.
- Blockers: none.
- Actions: verified live; no edits, no duplicate comment.
- Priority: low — correct, unchanged.

## #13 — Fleet content-creation throttle: remaining phases

- State: OPEN. Labels: enhancement, epic/fleet-orchestration, priority/high — sane.
- Gaps: none material. Acceptance present in substance as `### Acceptance (carried from code#2227)` with testable criteria. Sequencing dependency on phase 1 (hatch#3) is stated in body + Links.
- Strengths: full spec values carried intact from code#2227 (budgets, breaker rules, rollout order), design/PR links, merged implementation PR #18 documented in thread.
- Blockers: recorded — implementation is DONE and merged (PR #18, 2026-11-23); remainder is the warn-only week review + enforce decision, due ~2026-11-30, plus a ledger-coverage caveat to settle at that review. Both already recorded in the thread by the parallel census notes; no new blocker note needed.
- Actions: verified live (body + full comment thread); no edits, no duplicate comment.
- Priority: high — correct, unchanged. Needs-Drew: the enforce-flip decision at the warn-week review (~2026-11-30).

## #27 — seat exec file-content writes denied (EPERM) after boot 3d2f824a recycle

- State: OPEN. Labels: bug, priority/normal — sane.
- Gaps: no AC section; acceptable for an incident record whose ask (platform-side diagnosis of the boot-profile change) is stated plainly in the body. No residual fix.
- Strengths: precise incident record (boot id, timestamps, symptom matrix, workarounds); recovery comment (2026-11-25) records the symptom self-resolved ~40 min after onset with no deliberate fix.
- Blockers: recorded in substance — root cause never found; diagnosis is platform-side. Already stated in body + parallel census notes.
- Actions: verified live; no edits, no duplicate comment.
- Priority: normal — correct, unchanged.

## #30 — hatch primary cannot merge origin/main: platform guard refuses rename/unlink of TOOLS.md

- State: OPEN. Labels: bug, priority/high — sane.
- Gaps: no AC section; resolution paths are named concretely in the body (supervised merge window with guard lifted, or accepted in-place content merge) — acceptance in substance. No residual fix.
- Strengths: exemplary bug report (exact error, filesystem-level root cause, hazard handling documented); thread carries same-day clone-cleaning evidence updates (divergence growing 55 → 65 behind) and Felix scoping note proving the blockage is seat-specific.
- Blockers: the issue IS a blocker record; blocked on a platform-level answer — recorded in body and repeatedly in thread. Nothing unrecorded.
- Actions: verified live; no edits, no duplicate comment.
- Priority: high — correct, unchanged. Needs-Drew/platform: a platform-level answer (guard-lift window or accepted in-place merge) — already surfaced repeatedly by clone-cleaning passes.

## #33 — Dependency Dashboard (Renovate)

- State: OPEN. Labels: documentation, priority/low — sane for a bot dashboard.
- Gaps: no AC — not applicable: the body is Renovate-bot-maintained and self-updating; editing it would be overwritten and is not a census fix. No residual fix.
- Strengths: dashboard is current ("no open or pending branches") and lists detected dependencies by ecosystem (cargo, github-actions, npm).
- Blockers: none; no human work blocked.
- Actions: verified live (body + labels + the one existing Felix census comment); no edits, no duplicate comment. (Only one parallel census note exists on this issue — Felix — still no duplicate posted per instructions.)
- Priority: low — correct, unchanged.

## WAVE 2 TOTALS

- assigned: 9 (#1, #8, #9, #10, #11, #13, #27, #30, #33)
- audited: 9 (all re-verified live firsthand: state, body, labels, comments)
- edited: 1 (#1 — AC section appended; wave 1's `documentation` label confirmed landed and NOT re-applied)
- verified_complete: 8 (#8, #9, #10, #11, #13, #27, #30, #33 — complete as censused by the parallel lanes; live re-verification found no residual fix)
- not_edited: 8 (each with reason: already carried 2026-11-29 census note(s) from parallel lanes and live audit found labels sane, blockers recorded, acceptance present or in-substance — #33 additionally: bot-maintained body must not be edited)
- closed_since_enumeration: 0 (all 9 verified OPEN live)
- labels_added_count: 0 by wave 2 (wave 1's requested `documentation` on #1 confirmed present; priority/* labels present on all 9, values correct — no additions needed)
- ac_appended_count: 1 (#1)
- blockers_recorded_count: 0 new (#13's enforce-decision remainder, #27's platform diagnosis, #30's platform-guard blocker all already recorded in body/thread)
- reprioritizations: none (no old → new changes; all priority/* labels match the prose assessments)
- two-band moves flagged: none
- needs-Drew items: #13 — enforce-flip decision at the warn-week review, due ~2026-11-30 (implementation done; decision is the only remainder). #30 — platform-level answer on the standing-file guard (surfaced repeatedly already; listed for completeness). #8/#10 — optional Drew park/deletion calls on shipped records (recorded in their bodies; no action requested).
- stopped_early: n (fleet gh slow — most calls 20–85 s — but no rate-limit errors and no failed writes in wave 2; all 9 completed)
