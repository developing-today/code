# Issue census 2026-11-29 — group: dezren39/hatch-personal

Repo label-set note: this repo's label set differs sharply from the four fleet repos in the
2026-10-25 taxonomy. At audit start, live labels were only: GitHub defaults (bug, documentation,
enhancement, duplicate, question, wontfix, etc.) plus kind/enhancement, priority/normal,
status/needs-triage, queue/queued, task/triage, source/human, user/review, design, epic/atlas,
epic/design-register, epic/turso-cloudflare, epic/saas-service. There were NO priority/high|low|critical,
kind/bug, status/blocked|in-progress|parked, effort/_, area/_ or app/* labels. Where a fix needed one,
this census coined it per taxonomy rule 2 (coin labels freely): kind/bug, kind/docs, priority/high,
priority/low, status/blocked, status/in-progress, status/parked, effort/m, effort/l (9 labels created).

Concurrency note: a parallel Xaltha-seat census ran the same morning and posted "Census note"
comments plus some label fixes (priority/normal / bug / kind/enhancement on several issues);
this census re-verified live state per issue and did not duplicate those fixes. Active Felix lanes
on #86, #100, #144 were not disturbed — census edits there are labels + appended sections only.

Process note: fleet gh was extremely slow all run (cache-daemon failures, GraphQL context
deadlines). One service restart mid-run wiped /tmp scratch; work was rebuilt under
~/workspace/issue-census-2026-11-29/work-hp/. First driver pass hit transient state-check
failures on #2/#3/#12 and a comment failure on #1; a repair pass completed all four (rc=0,
comment URLs in work-hp/repair.log). No rate-limit (403/429) stop occurred.

## Per-issue records

### #1 — Add the hardware docs to the search embeddings index

- Verdict: verified-complete
- Gaps: none material.
- Strengths: exemplary — pipeline and exact source lists named, hardware-doc location and exclusion evidence measured, ground-truth acceptance query (Xteink X4, 800x480).
- Actions: none. Labels already complete (kind/enhancement, priority/normal, status/needs-triage, queue/queued, source/human, epic/atlas); `## Acceptance criteria` present. Census comment posted.

### #2 — Apps that start in hatch-personal and become core move to developing-today/code (first instance: Atlas embeddings index)

- Verdict: edited
- Gaps: acceptance under a `## Acceptance` heading, not a formal criteria section; no effort (standing tracker, not estimable — deliberate).
- Strengths: pattern, first instance, and the "Atlas stays until scheduled here" boundary unambiguous.
- Actions: AC appended y. Labels +/-: none. Priority: unchanged. Blocker: none.

### #3 — Index fleet repos' source code into the Atlas embeddings index

- Verdict: edited
- Gaps: acceptance was a sketch, not a formal criteria section.
- Strengths: current state verified at filing; dependency on #1's pattern named; links to code#2225 / code#2218.
- Actions: AC appended y. Labels +/-: none (already complete). Priority: unchanged.

### #12 — Repo hygiene: history & tip cleanup notes (low priority, measured 2026-10-31)

- Verdict: edited
- Gaps: no labels at all; no AC section; measured figures stale (predate the 2026-11-15/16 history rewrite recorded on #50).
- Strengths: thorough measured record; verdict against history rewrite reasoned; two open questions honestly marked as Drew's calls.
- Actions: labels + kind/docs, priority/low, status/needs-triage. AC appended y. Priority: none→low (matches title/body).

### #20 — Atlas production: writer stall (~22-min write latency) + Snowflake vector index not searchable

- Verdict: edited
- Gaps: no AC section (remediation sequence only); no kind/* label; live state unverified since 2026-11-05.
- Strengths: precise defect evidence; thread records defect 1 probed resolved (2026-11-04) and defect 2 root-caused (hosted Turso does not backfill vector indexes).
- Actions: labels + kind/bug, status/needs-triage, effort/m. AC appended y (requires fresh verification). Priority: normal, unchanged (defect 1 recorded resolved; defect 2 is an optimization).

### #24 — Atlas phase 2: content-addressed extracts and verified backup coverage

- Verdict: edited
- Gaps: acceptance as prose paragraph only; no kind/* or status/* label.
- Strengths: tight scope; Phase 1 dependency (#23, complete) named; slices landed via PR #60/#63/#67 (2026-11-23).
- Actions: labels + kind/enhancement, status/in-progress, effort/l. AC appended y. Priority: normal, unchanged.

### #25 — Atlas phase 3: backfill recoverable occurrences and publish provenance metadata

- Verdict: edited
- Gaps: acceptance as prose; no kind/* or status/*; phase dependency not reflected in labels.
- Strengths: never-invent-a-locator rule and superseding privacy directive explicit; context links present.
- Actions: labels + kind/enhancement, status/blocked. AC appended y. Blocker recorded y (depends on #24, still open). Priority: normal, unchanged.

### #26 — Atlas phase 4 (contingent): catalog, shard routing, and occurrence resolver

- Verdict: edited
- Gaps: only label was epic/atlas; no AC section.
- Strengths: contingency honestly framed with explicit start triggers.
- Actions: labels + kind/enhancement, priority/low, status/parked. AC appended y. Blocker recorded y (contingent trigger not occurred; follows #23-#25).

### #35 — Atlas collector (atlas-ingest.py) + full-corpus ingest (shipped — tracking home)

- Verdict: edited
- Gaps: no priority/* or status/*; no AC section. Shipped design record (register A1.1), not a work item.
- Strengths: status, living doc, register entry named; shipped counts recorded; open follow-ups visible.
- Actions: labels + priority/low, status/parked. AC appended y (record-completeness criteria).

### #36 — Atlas corpus build-out — Turso delta publish + full-corpus classification scheme-1.0 (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap as #35. Register A1.5.
- Strengths: both shipped pieces dated with counts and gate results; scheme friction recorded.
- Actions: labels + priority/low, status/parked. AC appended y.

### #37 — Atlas migration — sandbox → laptop (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register A1.6.
- Strengths: residual verification gap stated plainly in the body.
- Actions: labels + priority/low, status/parked. AC appended y.

### #38 — Atlas publish v2 — full-corpus rebuild for Turso (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register A1.7.
- Strengths: build independently verified with full counts; follow-ups traced to A1.9.
- Actions: labels + priority/low, status/parked. AC appended y.

### #39 — Atlas canonical-session rebuild pass (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register A1.10. Shortest of the register records, but complete.
- Strengths: approval and verification basis recorded.
- Actions: labels + priority/low, status/parked. AC appended y.

### #40 — Turso coordination schema in muse-meta (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register T1.
- Strengths: open residue (coordination cutover pick vs #42's Supabase schema) recorded, not lost.
- Actions: labels + priority/low, status/parked. AC appended y.

### #41 — Supabase DIY backups + $30 ceiling doctrine (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register X7.
- Strengths: doctrine, restore-test proof, and known limits all recorded.
- Actions: labels + priority/low, status/parked. AC appended y.

### #42 — Supabase agent schema + coordination platform (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register X8.
- Strengths: shipped surface itemized with live proof; open residue recorded.
- Actions: labels + priority/low, status/parked. AC appended y.

### #43 — Subscription / model tracker (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register X14.
- Strengths: private-repo rationale (personal billing detail) stated.
- Actions: labels + priority/low, status/parked. AC appended y.

### #45 — Modal GPU credit allocation design (shipped — tracking home)

- Verdict: edited
- Gaps: same lifecycle-label gap. Register gap entry G3.
- Strengths: partial-implementation state stated honestly (design decided; allocation ledger has no completion record).
- Actions: labels + priority/low, status/parked. AC appended y.

### #50 — Move sandbox backups to the laptop (Drew order 2026-11-14)

- Verdict: edited
- Gaps: acceptance as prose; the dead-mirror-chain blocker (from #100 item 3) not recorded here.
- Strengths: standing Drew order with verified constraints, concrete design, proof-before-cutover gate.
- Actions: labels + status/blocked, effort/m; priority/normal → priority/high (backup-of-record direction; first hop dead since 2026-11-14 — live exposure, one band). AC appended y. Blocker recorded y.

### #86 — autocommit: conflict markers committed into tracked state files; no merge-in-progress or marker guard

- Verdict: edited
- Gaps: no AC section; no kind/* or status label despite an active lane (Felix 0410-B, PR #158, laptop half via darwin-nix#2353).
- Strengths: hard evidence (16 marker files at named HEAD, 5 on origin/main); sandbox fix landed; remainder precisely scoped.
- Actions: labels + kind/bug, status/in-progress. AC appended y. Priority: normal, unchanged. Lane's in-flight work not duplicated.

### #87 — hatch-personal two-seat divergence: shared state JSONs conflict every merge; logs/init.log past GitHub 100MiB blob limit in unpushed snapshots

- Verdict: edited
- Gaps: no AC section; the Drew-decision blocker present only as a passing remark; no kind/* label.
- Strengths: excellent forensics — divergence counts, the exact 13 conflicting paths, blob mechanics, 2026-11-24 reconciliation.
- Actions: labels + kind/bug, status/blocked; priority/normal → priority/high (root cause behind #139/#143/#144; still taxes every cross-seat merge, one band). AC appended y. Blocker recorded y (Drew's call: per-seat state files vs moving state out of git). **Needs Drew personally.**

### #100 — sandbox backup jobs verify timers, not effects: sparse config snapshots, stalled home cycle, dead mirror chain

- Verdict: edited
- Gaps: no AC section; no kind/* or status label despite active lane work (Felix 0415-O; F1 + watchdog landed via PR #108).
- Strengths: evidence-first filing; three defects separately scoped; strong progress thread.
- Actions: labels + kind/bug, status/in-progress. AC appended y (split F1/F2/F3). Priority: normal, unchanged.

### #139 — Laptop hatch-personal clone: 2,053 unpushed commits to resolve (never delete; land or close out via PR)

- Verdict: edited
- Gaps: no labels at first audit (parallel census added priority/normal meanwhile); no formal AC section.
- Strengths: exemplary preservation rules; thread documents full resolution — 0 ahead / 0 behind verified 2026-11-28 (merge 82e42756ae + .fleet-session-id restore per Drew's reversal).
- Actions: labels + kind/bug, priority/normal. AC appended y (records criteria met 2026-11-28). Resolved and close-ready; census does not close issues.

### #143 — autocommit wedged 18h by a left-behind merge + silent stand-down; personal-repo git transport broken on this seat

- Verdict: edited
- Gaps: no labels at first audit (parallel census added the default `bug` meanwhile); no formal AC section.
- Strengths: complete incident record — transport root cause, 62-path merge recovery, PR #142 fix, live-tick verification; one open follow-up (durable home for per-URL credential routing).
- Actions: labels + kind/bug, priority/normal. AC appended y. Close-ready once the routing follow-up settles; census does not close issues.

### #144 — autocommit snapshot must never commit mass deletions of files the seat simply lacks (52922ea67: 5,300 files, ~2.19M deletions)

- Verdict: edited
- Gaps: no labels at first audit (parallel census added the default `bug` meanwhile); acceptance as prose list, not a formal section.
- Strengths: precise evidence (52922ea67); restoration recorded (c32b0c37f1); guard landed (PR #154), silently reverted by another seat's snapshot, re-landed — both guards verified on origin/main by the parallel census.
- Actions: labels + kind/bug, priority/normal. AC appended y (adds the seat-rollout criterion the recurrence exposed). Priority: normal.

## TOTALS

- assigned: 25
- audited: 25
- edited: 24
- verified_complete: 1 (#1)
- not_edited: 0
- closed_since_enumeration: 0
- labels_added_count: 50 (plus 9 labels coined/created in the repo: kind/bug, kind/docs, priority/high, priority/low, status/blocked, status/in-progress, status/parked, effort/m, effort/l; labels removed: 2 — priority/normal on #50 and #87 as part of reprioritization)
- ac_appended_count: 24
- blockers_recorded_count: 4 (#25, #26, #50, #87)
- reprioritizations: #50 priority/normal → priority/high (backup-of-record chain dead since 2026-11-14; live exposure); #87 priority/normal → priority/high (root cause of #139/#143/#144, still taxing every cross-seat merge). Both are one-band moves. No two-band-or-larger moves.
- stopped_early: n (completed after one service restart and a repair pass for #1/#2/#3/#12; no rate-limit stop)
