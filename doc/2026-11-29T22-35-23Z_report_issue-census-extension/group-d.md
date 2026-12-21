# Issue census extension 2026-11-29 — group D

Assignment: developing-today-forks/scoop-charmbracelet #2, #1; dezren39/hatch-drawer #1; dezren39/dezren39 #23, #3; dezren39/chunk-text #16, #15. All 7 re-verified live and read firsthand (full body + all comments) on 2026-11-29 via `fleet gh`. Census comments were posted under the fleet bot identity (developing-today-fleet[bot]).

## Repo blocker — developing-today-forks/scoop-charmbracelet is ARCHIVED

The repo is archived (confirmed live: `fleet gh repo view` → `isArchived: true`). The first two label-create attempts returned `HTTP 403: Repository was archived so is read-only`, and per the brief's stop rule all writes for this repo were stopped immediately (the write script was killed before any further attempts). Both issues were fully audited firsthand; the prepared census treatment (body files + comment files in `scratch/`) could not be applied. If the repo is ever unarchived, the prepared treatment is: #2 → kind/bug, priority/low, status/needs-triage, effort/s + appended criteria; #1 → kind/enhancement, priority/normal, status/needs-triage, effort/m + appended criteria.

## Repo label-set notes

- developing-today-forks/scoop-charmbracelet: only the 9 GitHub default labels; no taxonomy labels exist (and none can be created while archived).
- dezren39/hatch-drawer: GitHub defaults + `accessibility`; no taxonomy labels existed before this run.
- dezren39/dezren39: GitHub defaults + repo-specific app/readme-scribe, app/pm-stack, queue/parked, queue/claimed, work/assigned, user/escalated, and status/parked + status/in-progress (names match the taxonomy but with repo-local colors/descriptions — treated as existing). No kind/_, priority/_, or effort/* labels existed before this run.
- dezren39/chunk-text: GitHub defaults + `dependencies`; no taxonomy labels existed before this run.

## Per-issue records

### developing-today-forks/scoop-charmbracelet#2 — always shows all version as 'updated'

- Verdict: not-edited (repo archived/read-only — all writes return HTTP 403; stopped after the first failures per the brief)
- Live state: OPEN, created 2023-11-17, updated 2023-11-17. Labels before: []
- Strengths: title names the symptom precisely; the one-line body ("don't write output when old and new are same") states the exact desired behavior.
- Gaps: no acceptance criteria; no labels at all; no comments. Ownership note: this is filed against this fork's own bucket update tooling behavior (spurious 'updated' output), not a package request meant for the upstream bucket — it is this fork's bug.
- Blockers: none — none found. (The repo being archived blocks the census edits, not the issue's own work; unarchiving would also be a precondition for any fix.)
- Actions: labels created in repo [none — 403 archived]; labels added [none]; labels removed [none]; acceptance criteria appended no (prepared in scratch/scoop-2-body.md, not applied); census comment posted no (prepared in scratch/scoop-2-comment.md, not applied). Planned treatment recorded in the repo-blocker note above.

### developing-today-forks/scoop-charmbracelet#1 — no checksums

- Verdict: not-edited (repo archived/read-only — same as #2)
- Live state: OPEN, created 2023-11-06, updated 2023-11-06. Labels before: []
- Strengths: concrete ask (auto-check hash using the goreleaser checksum files `.txt`, `.pem`, `.sig`); the author's comment supplies the four reference links needed (goreleaser artifact verification + Scoop autoupdate-hash wiki pages).
- Gaps: no acceptance criteria; no labels at all. Ownership note: this concerns the manifests in this fork's bucket recording no checksums — this fork's own bucket work, not an upstream package request.
- Blockers: none — none found.
- Actions: labels created in repo [none — 403 archived]; labels added [none]; labels removed [none]; acceptance criteria appended no (prepared in scratch/scoop-1-body.md, not applied); census comment posted no (prepared in scratch/scoop-1-comment.md, not applied). Planned treatment recorded in the repo-blocker note above.

### dezren39/hatch-drawer#1 — replicate: format auto-fix workflow (auto-format) from developing-today/code PoC (#2015)

- Verdict: edited (labels only; body already complete)
- Live state: OPEN, created 2026-11-15, updated 2026-11-15. Labels before: []
- Strengths: exemplary body — PoC evidence verified with run/commit links, explicit scope for this repo (umbrella tier per developing-today/code#2017, accepted under developing-today/code#2230), the PoC's four invariants spelled out, an explicit fallback (close with evidence if the repo has no formattable sources), and a concrete `**Acceptance**` check. Parent recorded: developing-today/code#2015.
- Gaps: no taxonomy labels (repo carried only GitHub defaults + `accessibility`).
- Blockers: none — none found (the PoC it depends on is recorded in the body as landed and verified 2026-11-14).
- Actions: labels created in repo [kind/ci, priority/normal, status/needs-triage, effort/m]; labels added [kind/ci, priority/normal, status/needs-triage, effort/m]; labels removed [none]; acceptance criteria already-present (substance under the body's `**Acceptance**` heading — not duplicated; body not modified); census comment posted yes. Verified live after edit: exact 4-label end state, body unchanged, census comment is latest.

### dezren39/dezren39#23 — Security: Pin readme-scribe's transitive Docker image

- Verdict: edited
- Live state: OPEN, created 2026-11-05, updated 2026-11-24. Labels before: [bug, app/readme-scribe, queue/parked, status/parked]
- Strengths: precise security finding with line-linked evidence for both the workflow and the pinned action revision; impact stated plainly; suggested fix included; follow-up comments added the credential-persistence evidence (checkout token persisted in .git/config, readable by the container) and two independent re-verifications (2026-11-17, 2026-11-24) confirming the finding is still live; fix routed as queue task 23472.
- Gaps: no `## Acceptance criteria` section; bare default `bug` instead of a kind/* label; no priority/* or effort/*.
- Blockers: park recorded, not a hard blocker — agent-notes (2026-11-24) park the fix because open PR #34 changes the same workflow file; recorded resume condition: re-read #23 and PR #34 state/diff/ownership and proceed only after confirming no overlap. Already recorded in comments + status/parked/queue/parked labels, so no `## Blockers` body section was added; status/parked retained.
- Actions: labels created in repo [kind/security, priority/high, effort/m] (status/parked already existed); labels added [kind/security, priority/high, effort/m]; labels removed [bug — bare default superseded by kind/security]; repo-specific labels app/readme-scribe and queue/parked kept; acceptance criteria appended yes (original body verbatim); census comment posted yes. Verified live after edit: labels = [app/readme-scribe, queue/parked, status/parked, kind/security, priority/high, effort/m] (exactly one kind/priority/status/effort), body tail shows the appended criteria, census comment is latest.

### dezren39/dezren39#3 — Dependency Dashboard

- Verdict: not-edited (deliberate — Renovate bot dashboard; criteria/labels genuinely don't fit)
- Live state: OPEN, created 2022-08-19, updated 2026-11-29 (Renovate actively maintaining it). Labels before: []
- Strengths: the 3 comments carry a complete triage trail — the one actionable item (Config Migration Needed) was routed (queue task 23470), the checkbox ticked, and config migration PR #35 reviewed and merged 2026-11-24; no open or pending dependency branches remain.
- Gaps: none applicable — this is a living bot-maintained document Renovate rewrites on its own runs; any body edit would be overwritten and its lifecycle is owned by Renovate, not triage. Same treatment as the main census's dezren39/fleet#133 dashboard.
- Blockers: none — none found.
- Actions: labels created in repo [none for this issue]; labels added [none]; labels removed [none]; acceptance criteria appended no (deliberate); census comment posted yes (records the audit and the non-edit reasoning). Verified live: body untouched, no labels, census comment is latest.

### dezren39/chunk-text#16 — cumulative counting method

- Verdict: edited
- Live state: OPEN, created 2020-09-14, updated 2020-09-14. Labels before: []
- Strengths: the author's single comment works a concrete failing example end to end ('abcd' at limit 3 with a cumulative/rounding counter must chunk 'ab' + 'cd', not 'abc' + 'd') and names a reference direction (TwitterText).
- Gaps: issue body is empty — all substance lives in the comment; no acceptance criteria; no labels.
- Blockers: none — none found.
- Actions: labels created in repo [kind/feature, priority/low, status/needs-triage, effort/m] (shared with #15's creates: kind/enhancement, effort/s also created); labels added [kind/feature, priority/low, status/needs-triage, effort/m]; labels removed [none]; acceptance criteria appended yes (body was empty; criteria derived from the author's worked example); census comment posted yes. Verified live: exact 4-label end state, criteria in body, census comment is latest.

### dezren39/chunk-text#15 — word separator array

- Verdict: edited
- Live state: OPEN, created 2020-09-14, updated 2020-09-14. Labels before: []
- Strengths: the author's single comment is a complete mini-design — rename lastSpaceOrLength to lastWordOrLength, accept a `wordSeparator` array with an array-validation assert, default `[' ']`, driving use case `[' ', '\n']` for multiline text.
- Gaps: issue body is empty — all substance lives in the comment; no acceptance criteria; no labels.
- Blockers: none — none found.
- Actions: labels created in repo [kind/enhancement, effort/s] (plus the shared creates listed under #16); labels added [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels removed [none]; acceptance criteria appended yes (body was empty; criteria derived from the author's design comment); census comment posted yes. Verified live: exact 4-label end state, criteria in body, census comment is latest. Note: distinct from #16 (cumulative counting) — different ask, not a duplicate.

## Tallies

- developing-today-forks/scoop-charmbracelet: audited 2 / edited 0 / complete-as-is 0 / closed-since-enumeration 0 — both not-edited because the repo is archived (read-only).
- dezren39/hatch-drawer: audited 1 / edited 1 / complete-as-is 0 / closed-since-enumeration 0.
- dezren39/dezren39: audited 2 / edited 1 / complete-as-is 0 / closed-since-enumeration 0 — #3 deliberately not-edited (Renovate dashboard) with the reasoning posted in its census comment.
- dezren39/chunk-text: audited 2 / edited 2 / complete-as-is 0 / closed-since-enumeration 0.
- Labels created: hatch-drawer [kind/ci, priority/normal, status/needs-triage, effort/m]; dezren39 [kind/security, priority/high, effort/m]; chunk-text [kind/feature, kind/enhancement, priority/low, status/needs-triage, effort/m, effort/s]; scoop-charmbracelet [none possible — archived].
- Blockers recorded: dezren39/dezren39#23 (park vs PR #34, already recorded in its comments/labels; restated in the census comment). No other blockers found in the group.
