# Issue census 2026-11-29 — group opencode (developing-today-forks/opencode)

Run date: 2026-11-29. Access via `fleet gh` only. Assigned: 23 issues.

## STOPPING POINT — fleet gh failure (read first)

`fleet gh` degraded and then failed repeatedly during this run:

- Early calls succeeded but slowly (~30–60s each, "no cache daemon answered … resolving in-process").
- From ~14:12 CST onward, plain `fleet gh issue view` calls timed out at 300s with zero bytes returned (#2290, #2295), a 90s probe of #2948 (title/state only) also returned no data, and the cache daemon at 127.0.0.1:4802 answered with "response read failed: Resource temporarily unavailable (os error 11)" / connection refused.
- No explicit HTTP 403/429 rate-limit wording was returned, but the repeated-failure stop rule in the census brief applies: work stopped rather than retrying in a loop.
- Consequence: live state was fetched for 6 of 23 issues; comments were skimmed for 2 of 23 (#374, #1651). NO label edits, body edits, or census comments were posted for any issue — every write goes through the same failing `fleet gh` path, and posting census comments for issues whose live state could not be re-verified immediately before the edit would violate the brief. The audit findings for the 6 read issues are recorded below so a follow-up run can apply the planned fixes without redoing the analysis.

## #374 — Migrate the fleet to OpenCode 2

- Verdict: not-edited — audited live (body, labels, comments), fixes planned but fleet gh failed before any write.
- Gaps: no status/* (or queue/_/work/_) lifecycle label. Body still cites #365 (Actions disabled) as the set-(a) blocker; comments (2026-11-24, 2026-11-27, 2026-11-28 lane notes) record #365 is CLOSED — the current gate is downstream developing-today/code#730 still open, plus openchamber#384.
- Strengths: clear Why, breaking changes, full set list, downstream links, checkbox Acceptance criteria present. Live labels: kind/feature, priority/high, effort/l, source/creator, meta/enriched, meta/epic, epic/opencode-platform, design/opencode-2-migration.
- Actions planned (NOT applied): add a status/* lifecycle label (parked/blocked per the verified-park lane notes); census comment recording the stale #365 blocker text and the current downstream gate. AC appended: n/a (present). Priority: high — correct for the migration origin epic, no change.

## #1651 — fix(providers): cloudflare-ai-gateway credential fails upstream auth (code 10000), blocking clef classifications

- Verdict: not-edited — audited live (body, labels, comments), fixes planned but fleet gh failed before any write.
- Gaps: no status/* lifecycle label despite being blocked in fact.
- Strengths: precise defect statement, byte-identical live 401/code-10000 evidence on both doors, scoped repair steps, Acceptance criteria present, credential-by-name handling criterion. Comments show repeated triage re-verification, a 2026-11-27 won't-do decision, and a 2026-11-29 reopening with a fresh live probe via #2790 confirming error 10000 persists.
- Blocker (recorded in body follow-up 2026-11-24 and comments): credential repair is an account-holder action. NEEDS DREW PERSONALLY for the credential repair itself.
- Actions planned (NOT applied): add status/blocked; census comment recording the blocker. AC appended: n/a (present). Priority: high — correct, no change. Live labels: kind/bug, priority/high, effort/m, meta/enriched.

## #1677 — Design: search providers behind the façade — one common search endpoint vs per-provider adapters per tool

- Verdict: not-edited — audited live (body, labels; comments not fetched before the failure), fixes planned but fleet gh failed before any write.
- Gaps: no status/* lifecycle label (has task/triage + user/review only).
- Strengths: parent #1146 linked, problem statement, Drew's ask paraphrased, filing-time code skim with its limits honestly stated, Acceptance criteria present.
- Actions planned (NOT applied): add status/needs-review (user/review intake); census comment. AC appended: n/a (present). Priority: low — defensible for an exploratory not-yet-scoped design, no change. Live labels: kind/enhancement, priority/low, effort/m, source/creator, meta/enriched, task/triage, user/review, design.

## #1680 — Design: custom + live audio through the façade — custom formats and realtime bidirectional (duplex) audio

- Verdict: not-edited — audited live (body, labels; comments not fetched before the failure), fixes planned but fleet gh failed before any write.
- Gaps: no status/* lifecycle label (has task/triage + user/review only).
- Strengths: parent #1146 linked, exploratory scope honestly framed, problem + Drew's ask + expanded design points, Acceptance criteria present.
- Actions planned (NOT applied): add status/needs-review; census comment. AC appended: n/a (present). Priority: normal — sane, no change. Live labels: kind/enhancement, priority/normal, effort/m, source/creator, meta/enriched, task/triage, user/review, design.

## #1708 — Tool-call support across custom providers — audit + tracking (2026-11-05)

- Verdict: not-edited — audited live (body, labels; comments not fetched before the failure). No metadata gaps found in what was read; census comment still owed (could not post).
- Gaps: none found in body/labels. Blocker state (status/blocked + queue/blocked) is labelled; sub-issues #1703–#1707 carry the components.
- Strengths: Drew's directive quoted with date, evidence location named, per-provider PASS/FAIL headline results, sub-issue list, Acceptance criteria present.
- Actions planned (NOT applied): census comment only ("verified complete" wording pending a comments skim). AC appended: n/a (present). Priority: normal — sane, no change. Live labels: kind/enhancement, priority/normal, effort/m, source/queue-worker, status/blocked, queue/blocked, meta/enriched, epic/opencode-platform, task/small-fix.

## #1876 — Wire-identity conformance program: per-provider User-Agent verification, binary drift watch, and tool-call probes

- Verdict: not-edited — audited live (body, labels; comments not fetched before the failure), fixes planned but fleet gh failed before any write.
- Gaps: no status/* lifecycle label and no source/* label (taxonomy minimum signal is kind + source + lifecycle).
- Strengths: Drew's directive quoted with date, recurring weekly job `weekly-binary-wire-check` named, ground-truth rule stated, scorecard v1 in body, Acceptance criteria present.
- Actions planned (NOT applied): add a status/* lifecycle label (in-progress fits a running program); census comment noting the missing source/* label. AC appended: n/a (present). Priority: normal — sane, no change. Live labels: kind/infrastructure, priority/normal, effort/l, meta/enriched, epic/opencode-platform.

## Not audited — fleet gh failed before live fetch (17 issues)

For each: verdict not-edited, reason = live state could not be fetched (fleet gh repeated timeouts, see stopping point above). Snapshot labels from the enumeration file were NOT treated as live verification, and no edits or comments were attempted.

- #2290 — OpenCode 2 migration follow-through: port the v1 plugins (mcpx bridge, mcpx-session, subtask2) and rebase the fork
- #2295 — OpenCode 2 fleet migration — core migration (tracking home)
- #2319 — epic: opencode fork — platform work
- #2490 — quota credential: provider-only session-cookie credential in the server credential store (code#5060 fix)
- #2491 — consolidation: merge OpenChamber's server-side control into OpenCode (Drew ruling, code#5060)
- #2492 — spike: evaluate TursoDB (Rust SQLite rewrite, not libsql) as the database engine behind the sqlite seam
- #2638 — main CI failure: developing-today-forks/opencode — agents workflow (run 44247391571)
- #2677 — Follow-ups from the 2026-11-22 upstream sync
- #2770 — cli-rs: regenerated types require sections/models that leaner wire payloads omit — decide the tolerance policy
- #2775 — fix(core): surface ambiguous outcomes when command recovery may replay side effects
- #2785 — CI run silence: developing-today-forks/opencode — no completed Actions run within threshold
- #2795 — surface: remaining slices of route_attempt read API after #2497 slice 1 (from #2746)
- #2811 — i18n(app): translate the provider.custom.* strings beyond English
- #2875 — Merge-forward upstream dev into fork main (carry strategy from #2290 slice 2)
- #2881 — fix(core): xAI OAuth decode throws fiber defects on malformed 200 bodies instead of failing typed
- #2946 — main typecheck red: 8 errors in 4 files (packages/core) — blocks parked PR verification
- #2948 — fix(core): webfetch skips requested conversion for mixed-case HTML and advertised XHTML

No issue was found CLOSED among the 6 live-fetched; closed-since-enumeration could not be determined for the other 17.

## TOTALS

- assigned: 23
- audited: 6 (live body+labels fetched: #374, #1651, #1677, #1680, #1708, #1876; comments skimmed for #374 and #1651 only)
- edited: 0
- verified_complete: 0 (no census comments could be posted; #1708 had no gaps in body/labels but its census comment is still owed)
- not_edited: 23 — 6 audited with planned fixes unapplied + 17 never fetched; single concrete reason for all: `fleet gh` repeated failure (cache daemon EAGAIN/connection-refused, 300s timeouts returning zero bytes) made live re-verification and all writes impossible
- closed_since_enumeration: 0 confirmed (undetermined for the 17 unfetched issues)
- labels_added_count: 0
- ac_appended_count: 0 (all 6 audited issues already had an Acceptance criteria section)
- blockers_recorded_count: 0 posted (1 blocker documented in this record for #1651; #374's stale #365 blocker text also documented here)
- reprioritizations: none (no two-band moves; no priority changes judged necessary among the 6 audited)
- stopped_early: yes — fleet gh repeated failure as detailed in the stopping-point section above; last successful live fetch ~14:06 CST, stop after three consecutive failed probes ending ~14:27 CST

## Needs Drew personally

- #1651 — the Cloudflare AI Gateway credential repair is recorded on the issue as an account-holder action; the defect was re-verified live on 2026-11-29 via #2790 and blocks Clef classifications.

## Recommended follow-up

Re-run this group once `fleet gh` is healthy: apply the planned label fixes on #374, #1651, #1677, #1680, #1876, post all 23 census comments (findings for the first 6 are pre-written above), and audit the 17 unfetched issues in full.

---

# WAVE 2 — the 17 issues not audited in wave 1 (run 2026-11-29, afternoon CST)

Scope: #2290, #2295, #2319, #2490, #2491, #2492, #2638, #2677, #2770, #2775, #2785, #2795, #2811, #2875, #2881, #2946, #2948. Access via `fleet gh` only; `fleet gh` was healthy this run (one transient timeout on the first #2785 fetch — its thread is ~990 KB / 792 comments — retried successfully with backoff; no 403/429 rate-limit responses).

Headline finding: **every one of the 17 already carried TWO 2026-11-29 census notes from parallel lanes** — lane CEN-X02 (~14:34–14:37Z) and a Felix census pass (~14:54–14:56Z) — which between them had already applied the day's label fixes and blocked_by edges. Per the brief, this wave skimmed those notes, did not duplicate their verdicts, independently re-verified live state (state, body, labels, comments) for all 17 immediately before writing, applied only residual fixes, and posted one short wave-2 comment per open issue saying so. Fixes the parallel lanes applied today (credited here, not re-done): #2295 +kind/design; #2319 +kind/chore; #2638 +status/blocked, −status/needs-triage; #2677 +status/blocked; #2775 −status/parked (dual-status conflict cleaned); #2811 +status/blocked; #2875 +status/in-progress and blocked_by edge #2290→#2875; #2881 +status/blocked, −status/needs-triage, blocked_by edge #2881→#2946; #2946 +status/in-progress, −status/needs-triage; #2948 +status/in-progress (before it closed).

## #2290 — OpenCode 2 migration follow-through: port the v1 plugins and rebase the fork

- Verdict: edited (one residual label fix) + wave-2 census comment posted.
- Gaps found by this pass: no lifecycle `status/*` label (taxonomy minimum signal is kind + source + lifecycle); the parallel notes called the label set complete but neither added one. All three plugins are dispositioned (mcpx bridge done via core v2; mcpx-session done, code PR #14331; subtask2 retired by decision 2026-11-24); sole remainder is the #2875 merge-forward, already linked by a native blocked_by edge (Felix pass).
- Strengths: Drew's 2026-10-24 directive quoted, scope explicit, Acceptance criteria present (plus an "Acceptance check" section).
- Actions: added `status/blocked` (verified live immediately before the edit; read-back confirms the label is on the issue). Priority: normal — verified, no change.

## #2295 — OpenCode 2 fleet migration — core migration (tracking home)

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass added kind/design today. Body is explicit that it stays open until Drew parks/abandons it or a successor supersedes it.
- Strengths: accurate shipped record (2026-10-24, fleet on OpenCode 2.x; living doc + design-register F3.1 pointers); live follow-through correctly hived off to #2290. Acceptance criteria present.
- Priority: low — verified correct for a shipped record. NEEDS DREW: park / abandon / supersede / keep as standing record.

## #2319 — epic: opencode fork — platform work

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. The body's `## Acceptance` checklist is an in-substance acceptance-criteria section — recorded, not duplicated with an appended section. Body child checklist is the 2026-11-12 snapshot (most listed children have since closed); both parallel notes record the live open set (seven `epic/opencode-platform` issues, all native sub-issues per the 2026-11-27 reconciliation). Felix pass added kind/chore today.
- Strengths: concrete epic acceptance (sub-issue linking, filing discipline, close conditions); meta/epic + epic/opencode-platform labels present.
- Priority: normal — verified, no change.

## #2490 — quota credential: provider-only session-cookie credential in the server credential store (code#5060 fix)

- Verdict: verified complete, no residual changes; wave-2 census comment posted. (Hard-stop scope noted: census metadata treatment only, per the 2026-11-29 08:00 CST scope ruling; the underlying work was not touched.)
- Gaps: none in metadata. All code slices merged (PR #2498, PR #2797, developing-today/code PR #14628); remainder is deployment-side only and recorded on the thread.
- Strengths: Drew's 2026-11-15 ruling recorded verbatim (option (a) approved, (b) rejected); credential-store seam pointed at file level; Acceptance criteria present; status/blocked accurate.
- Priority: normal — verified, no change. NEEDS DREW / deployment side: the four deployment steps owned by developing-today/code#5060 (deploy the provider-only route — the live server still 404s it; bind the OpenDesign session-cookie credential in the standing store; verify a live quota answer; retire the OpenChamber-managed path).

## #2491 — consolidation: merge OpenChamber's server-side control into OpenCode (Drew ruling, code#5060)

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Sequencing dependency on #2795 recorded in prose by both parallel passes; Felix pass explicitly judged it sequencing rather than a hard block and added no blocked_by edge — this pass concurs.
- Strengths: ruling quoted; verified OpenChamber control inventory; landed ledger current (#2494/PR #2496, #2497/PRs #2746/#2829, PRs #2940/#2949 landed today); Acceptance criteria present; status/parked + queue/parked consistent.
- Priority: normal — verified, no change.

## #2492 — spike: evaluate TursoDB as the database engine behind the sqlite seam

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none material. Spike acceptance met (TursoDB backend behind the seam in PR #2499; gap list recorded — FTS5 via Tantivy per Drew's 2026-11-16 ruling, MVCC off; go decision on record per Drew's "switch is a GO"); single remainder is PR #2499 landing.
- Strengths: question pinned precisely (TursoDB, not libsql); seam mapped; Acceptance criteria present; status/in-progress + work/assigned accurate.
- Priority: normal — verified, no change.

## #2638 — main CI failure: agents workflow (run 44247391571)

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Root cause determined 2026-11-18 (shared pm-dispatch service failure, not this repo's workflow); dispatch-side root cause recorded 2026-11-23 from code#6992 work. Felix pass added status/blocked today; CEN-X02 removed stale status/needs-triage.
- Strengths: clean original filing (run id, step, 502 retry sequence, prompt/OIDC ruled out); recurrences correctly deduped onto this tracker (116 comments); sibling tracker openchamber#1642; Acceptance criteria present.
- Priority: normal — verified, no change. Blocker (external, recorded): pm-dispatch service fix/verification by its owners; not closable by an opencode-repo lane.

## #2677 — Follow-ups from the 2026-11-22 upstream sync

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass added status/blocked today. Two blockers recorded on the thread: (1) queue task 25472 (bounded-http + numeric-boundaries allowlist triage, ACP wake-streaming port) is parked at a write-credential checkpoint — pushes rejected 403 under an identity without write access on this repo; (2) the aarch64-linux `nix/hashes.json` entry waits on the owner-side Actions-enablement decision (same root condition as #2785; prose link recorded, no blocked_by edge — the item waits on a decision, not on runs resuming).
- Strengths: honest landed/still-open ledger (restorations #2683/#2684/#2685; PRs #2809/#2815 landed since; x86_64-linux hash verified); Acceptance criteria present.
- Priority: normal — verified, no change. NEEDS DREW: the aarch64 Actions-enablement decision (blocker 2).

## #2770 — cli-rs: regenerated types require sections/models that leaner wire payloads omit — decide the tolerance policy

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: no metadata gaps. The open item is the decision itself: no decision record exists yet (strict vs tolerant vs per-payload), and the acceptance checkboxes are untouched. PR #2784 (regenerated types) is merged; PR #2768 already adapted in-repo fixtures.
- Strengths: precise evidence (ConfigUpdatedData strictness vs the F.7 parity fixture and TS `solid-refresh.test.ts`; ProviderInfoWithModels.models required); status/parked + queue/parked accurate for a parked decision item; Acceptance criteria present.
- Priority: normal — verified, no change. NEEDS DREW (or a designated decider): pick the tolerance policy.

## #2775 — fix(core): surface ambiguous outcomes when command recovery may replay side effects

- Verdict: verified complete, no residual changes; wave-2 census comment posted. PRs #2788/#2794 were NOT touched and nothing was merged, per the brief.
- Competing-PRs state (recorded factually; already on the thread): the 2026-11-24 triage note records two competing implementations of the same design — PR #2788 (head e9caa8bcd) and PR #2794 — diverged from each other (15 ahead / 1 behind at that check); the 2026-11-26 note records PR #2794 still OPEN, MERGEABLE/CLEAN, and PR #2788 still OPEN/CLEAN and unmerged, its superseding close pending. Today's parallel notes cover PR #2788 only: its merge gate is the FU-1/FU-2 hangs on `test/workspace.test.ts` (28 pass / 2 fail at PR head; current main green), and lane 0640-E's bisect (2026-11-29, after the parallel census notes) isolated the migration/schema group as the failing half, with two isolation runs queued behind the executor backlog at its 17:35Z handoff.
- Gaps: none residual — CEN-X02 removed the conflicting status/parked today, leaving status/in-progress, which matches the live claim.
- Strengths: precise defect mechanics with file:line pointers (operation.ts, execution.ts, command.ts); Acceptance criteria present.
- Priority: normal — verified, no change.

## #2785 — CI run silence: no completed Actions run within threshold

- Verdict: verified complete, no residual changes; wave-2 census comment posted. (First live fetch timed out once on the ~990 KB thread; retried with backoff and verified in full — body, labels, diagnosis comments, recent heartbeat comments.)
- Gaps: none in metadata. Cause diagnosed 2026-11-24: `workflow_dispatch` returns HTTP 422 "Actions has been disabled for this repository" while permission/API reads look healthy; no completed run since 2026-11-20 (run 44838977097); heartbeat still posting "still silent" passes today (792 comments).
- Strengths: correct one-tracker-per-silent-repo design; Acceptance criteria present; labels complete (status/blocked, queue/blocked, user/escalated, kind/bug).
- Priority: high — verified (this also gates fork CI verification fleet-wide), no change. NEEDS DREW / account holder: file the GitHub Support case for the Actions-disabled 422 — only the account holder can; no agent-side fix exists.

## #2795 — surface: remaining slices of route_attempt read API after #2497 slice 1 (from #2746)

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none in metadata. Two remainders named on the thread: gap 4 (per-message attribution rows) and the OpenChamber consumer re-point (openchamber-repo slice, unblocked server-side today by PRs #2940/#2949). No blocked_by edge applies.
- Strengths: falsifiable acceptance (every #2497 slice landed via a merged PR referencing this issue or explicitly descoped with rationale); slice ledger current (slices 1–4 + gap 2 landed, gap 3 already served by `targetTotals`); status/in-progress accurate.
- Priority: normal — verified, no change.

## #2811 — i18n(app): translate the provider.custom.* strings beyond English

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass added status/blocked today. Blocker recorded: per `packages/app/AGENTS.md` localization rules, translations land separately after human language review and must not be generated from model knowledge alone (owner ruling 2026-11-26); vehicle is queue task 24232 (parked); an agent lane stood down on this today for exactly that reason — not agent-lane work. The acceptance's fallback branch (locales recorded as explicitly untranslated) was satisfied by lane VQ's 2026-11-26 disposition.
- Strengths: quantified gap verified twice (27 `provider.custom.*` keys in en.ts, zero in the other 67 locale files); placeholder constraints named; duplicate #2814 correctly closed into this tracker.
- Priority: low — verified, no change. NEEDS DREW / human side: route the 27 keys through the language-review pipeline via task 24232, or explicitly park.

## #2875 — Merge-forward upstream dev into fork main (carry strategy from #2290 slice 2)

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass added status/in-progress and the blocked_by edge #2290→#2875 today; CEN-X02 removed stale status/needs-triage. Claimed today by Xaltha lane 0647-L12 (dedicated merge lane). The dated inventory (2026-11-28: merge-base 9b1cdf0167, 132 true conflict files) must be refreshed before executing — the packet itself instructs this.
- Strengths: proper execution packet (Option C merge-forward decided; carry rules for fork-only subsystems; uncarriable patches to be named, never dropped silently); Acceptance criteria present.
- Priority: normal — verified, no change.

## #2881 — fix(core): xAI OAuth decode throws fiber defects on malformed 200 bodies instead of failing typed

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass today added the native blocked_by edge #2881→#2946 and status/blocked (stale status/needs-triage removed). Fix implemented as PR #2898 (sibling `decodeUnknownEffect` pattern + `catchDefect`, diff-verified firsthand today by lane 0415-M); its wake is main-baseline typecheck green (#2946), then exact-head run + merge.
- Strengths: complete pickup packet (throwing `decode` at xai.ts:229-234, both throw stages, full blast radius, sibling-provider precedent); Acceptance criteria present.
- Priority: low — verified by both parallel passes and this pass (narrow trigger: malformed 200 bodies), no change.

## #2946 — main typecheck red: 8 errors in 4 files (packages/core) — blocks parked PR verification

- Verdict: verified complete, no residual changes; wave-2 census comment posted.
- Gaps: none residual. Felix pass added status/in-progress today; CEN-X02 removed stale status/needs-triage. Fix claimed (lane 0640-L, resumed by 0640-O, branch fix-typecheck-2946).
- Strengths: firsthand-measured filing (fleet-command run 46252507793: 8 errors in 4 files, both root shapes named); blast radius explicit — PRs #2898 (#2881), #2914 (#2913), #2915 (#2890) parked on this baseline; Acceptance criteria present.
- Priority: high — verified correct (CI/unblocking class), no change.

## #2948 — fix(core): webfetch skips requested conversion for mixed-case HTML and advertised XHTML

- Verdict: CLOSED since enumeration — recorded, no wave-2 comment posted (per the brief: record and move on). It already carried both parallel census notes today.
- State at this pass: CLOSED. Fix implemented by felix lane 0640-W as PR #2951 (normalized-MIME conversion dispatch for `text/html` / `application/xhtml+xml` + regression tests); verified on the thread (fleet-command run 46270054880: webfetch suite 93 pass / 0 fail, incl. the new mixed-case/XHTML regression test; the run's typecheck failures are exactly #2946's pre-existing baseline, zero in the touched files).
- Strengths: exemplary filing (file:line evidence against fresh main, branch reproduction against the extracted `convert` function, acceptance covering the parameter-substring trap). Labels at closure: kind/bug, priority/normal, status/in-progress, app/core, effort/s — all sane.
- Priority: normal — was correct, no change.

## TOTALS — WAVE 2

- assigned: 17
- audited: 17 (live body + labels + comments verified for all 17; #2785 verified on a retry after one transient fetch timeout; #2948 verified at CLOSED state)
- edited: 1 (#2290: +status/blocked) — plus wave-2 census comments posted on all 16 open issues (16 comments, all confirmed exit 0; #2290's comment and label read back live)
- verified_complete: 16 (the 16 open issues: 15 needed no residual fix beyond the parallel lanes' work today; #2290 completed by this pass's label fix)
- not_edited: 1 — #2948, concrete reason: CLOSED since enumeration (fix PR #2951 implemented and verified on the thread); brief directs record-and-move-on for closed issues, and it already carried both parallel census notes
- closed_since_enumeration: 1 (#2948)
- labels_added_count: 1 (status/blocked on #2290; the parallel lanes' same-day label fixes are credited in the headline finding, not counted here)
- ac_appended_count: 0 (all 17 already carried an Acceptance criteria section or an in-substance equivalent — #2319's `## Acceptance` checklist)
- blockers_recorded_count: 0 new by this pass (every real blocker was already recorded on its thread, several by the parallel lanes today: blocked_by edges #2290→#2875 and #2881→#2946; prose/label blockers on #2490, #2491, #2638, #2677, #2785, #2811)
- reprioritizations: none (all 17 priorities independently verified against impact: #2785 high, #2946 high, #2295 low, #2811 low, #2881 low, rest normal — all correct)
- two-band-or-larger moves: none
- stopped_early: no

## Needs Drew personally — wave 2

- #2785 — file the GitHub Support case for the Actions-disabled 422 on this repo; account-holder only, no agent-side fix, and it gates fork CI verification fleet-wide.
- #2295 — park / abandon / supersede / keep decision on the shipped-migration tracking home; closure is Drew's call by the issue's own terms.
- #2770 — decide the cli-rs tolerance policy (strict vs tolerant vs per-payload) or name a designated decider.
- #2677 — the aarch64-linux Actions-enablement decision that the remaining `nix/hashes.json` entry waits on.
- #2811 — human language-review pipeline (queue task 24232) is the only route for the 27 keys; a Drew-side decision is needed if the pipeline stays stalled.
- #2490 — deployment remainder owned by developing-today/code#5060, including binding the OpenDesign session-cookie credential in the standing store (deployment/human side, not another code slice).
