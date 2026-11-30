# Issue census 2026-11-29 (extension) — group C

Scope: developing-today/scoop-developing-today #9, #8, #7, #6, #5, #4, #2 and developing-today/MastodonFriendCheck #11, #10, #9, #8. All work via `fleet gh` only. No issue was closed; no closing keywords used anywhere. Every issue was live re-verified (state, body, labels, all comments) immediately before editing, and re-verified after: labels match the target end state, appended `## Acceptance criteria` present in the body tail where appended, and the census comment is the latest comment on every issue.

Channel note: `fleet gh` was very slow at times (~30–50s per call during label creation and the apply run) but never failed with deadline/cache-daemon errors; no repo's writes had to be stopped. Both repos carried ONLY GitHub default labels before this run — no taxonomy labels existed in either repo, and no assigned issue carried any label at all.

Duplicates check (scoop repo): all seven asks are distinct — font-patcher (#9), charm skate (#8), grafana (#7), hash check (#6), copied files (#5), allow github homepage (#4), Dependency Dashboard (#2). No same-package duplicate pairings found; nothing paired, nothing closed.

## Labels created

developing-today/scoop-developing-today (6): kind/enhancement, kind/chore, priority/low, status/needs-triage, effort/s, effort/m — all with the exact taxonomy colors/descriptions from the brief.

developing-today/MastodonFriendCheck (9): kind/feature, kind/bug, kind/question, priority/low, priority/normal, status/needs-triage, effort/xs, effort/s, effort/m — same taxonomy source.

## Per-issue records

### developing-today/scoop-developing-today#9 — font-patcher

- Verdict: edited
- Live state: OPEN, created 2024-01-02, updated 2024-01-02. Labels before: []
- Strengths: package ask identifiable from title + Nerd Fonts link in body; comments add the related developing-today/cli issue link and the FontForge Windows download (font-patcher's key dependency).
- Gaps: link-only one-line body with no stated deliverable; no acceptance criteria; no labels.
- Blockers: none — no named wait on a person, decision, or external service in body/comments.
- Actions: labels created in repo [kind/enhancement, kind/chore, priority/low, status/needs-triage, effort/s, effort/m]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes; census comment posted yes (verified latest).

### developing-today/scoop-developing-today#8 — charm skate

- Verdict: edited
- Live state: OPEN, created 2024-01-02, updated 2024-01-02. Labels before: []
- Strengths: body is a complete plan in one paragraph — charm ships its own bucket, this bucket kept only `skate`, end state named: copy skate here, archive the old bucket, remove the old bucket from cli.
- Gaps: no acceptance criteria; no labels; the archive/removal steps live outside this repo and had no checklist.
- Blockers: none — the cross-repo steps are part of the ask itself, not a named external wait.
- Actions: labels created in repo [see repo list above]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes; census comment posted yes (verified latest).

### developing-today/scoop-developing-today#7 — grafana

- Verdict: edited
- Live state: OPEN, created 2024-01-02, updated 2024-01-02. Labels before: []
- Strengths: package/platform unambiguous (Grafana Windows download linked); comments narrow it to the OSS edition and raise the right question — also ship grafana-enterprise, following how the main bucket handles dual editions.
- Gaps: link-only body; dual-edition decision left open in comments; no acceptance criteria; no labels.
- Blockers: none — the dual-edition question is an internal design choice for the eventual worker, not a named external wait.
- Actions: labels created in repo [see repo list above]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes; census comment posted yes (verified latest).

### developing-today/scoop-developing-today#6 — hash check

- Verdict: edited
- Live state: OPEN, created 2023-11-11, updated 2023-11-11. Labels before: []
- Strengths: body names the mechanism (use the regular json / goreleaser hash file; autoupdate updates that version occurrence too); comment links the authoritative Scoop wiki page on adding hashes to autoupdate.
- Gaps: no acceptance criteria; in-scope manifests not identified; no labels.
- Blockers: none.
- Actions: labels created in repo [see repo list above]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/m]; labels removed []; acceptance criteria appended yes (original body, including its CRLF line endings, preserved verbatim); census comment posted yes (verified latest).

### developing-today/scoop-developing-today#5 — copied files

- Verdict: edited
- Live state: OPEN, created 2023-11-11, updated 2023-11-11. Labels before: []
- Strengths: body states both the suspicion (only autoupdate is used; other copied files probably deletable) and the correct caution (they might be used by Scoop client-side — confirm first).
- Gaps: no inventory of the files in question; no acceptance criteria; no labels.
- Blockers: none — the confirmation the body asks for is part of the work itself, not a named external wait.
- Actions: labels created in repo [see repo list above]; labels added [kind/chore, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes; census comment posted yes (verified latest).

### developing-today/scoop-developing-today#4 — allow github homepage

- Verdict: edited
- Live state: OPEN, created 2023-11-11, updated 2023-11-11. Labels before: []
- Strengths: body gives both manifest patterns that must work with real examples — GitHub homepage with `"checkver": "github"` (nvm-windows) and non-GitHub homepage with an explicit github checkver object (cmder) — and states the expected outcome ("both of these should work").
- Gaps: expectation existed in prose only, no acceptance criteria section; no labels.
- Blockers: none.
- Actions: labels created in repo [see repo list above]; labels added [kind/enhancement, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes (original body preserved verbatim); census comment posted yes (verified latest).

### developing-today/scoop-developing-today#2 — Dependency Dashboard

- Verdict: not-edited (bot-maintained Renovate tracker — body/label edits do not fit by design; census comment posted with the reasoning, matching the precedent set for the fleet repo's Dependency Dashboard in the main census)
- Live state: OPEN, created 2023-11-08, updated 2026-11-24 (Renovate keeps it current). Labels before: [] (still [] after, deliberately)
- Strengths: standard Renovate dashboard — config-migration prompt, "no open or pending branches", detected dependencies (GitHub Actions across the bucket's workflows), all maintained by the bot itself.
- Gaps: none a census edit could fix — no human ask to accept against; future dependency PRs are the work items, not this dashboard.
- Blockers: none.
- Actions: labels created in repo [see repo list above — created for the repo's other issues]; labels added []; labels removed []; acceptance criteria appended no (not applicable); census comment posted yes (verified latest).

### developing-today/MastodonFriendCheck#11 — replicants notes

- Verdict: edited
- Live state: OPEN, created 2023-02-23, updated 2023-02-23. Labels before: []
- Strengths: the one concrete artefact — the replicants.cafe notes link — is preserved as the body; exactly one external source to review.
- Gaps: no stated ask at all (link-only body, no explanation of what the notes are for); no acceptance criteria; no labels.
- Blockers: none.
- Actions: labels created in repo [kind/feature, kind/bug, kind/question, priority/low, priority/normal, status/needs-triage, effort/xs, effort/s, effort/m]; labels added [kind/question, priority/low, status/needs-triage, effort/xs]; labels removed []; acceptance criteria appended yes; census comment posted yes (verified latest).

### developing-today/MastodonFriendCheck#10 — resolve lingering issues with double remote

- Verdict: edited
- Live state: OPEN, created 2023-02-10, updated 2023-02-10. Labels before: []
- Strengths: title names the problem area (lingering issues with a "double remote").
- Gaps: body completely empty — no description of the double-remote behaviour, no reproduction, no list of the lingering issues; no acceptance criteria; no labels. What this issue lacks is information; the appended criteria ask the eventual worker to record the description/enumeration on the issue first.
- Blockers: none — the issue claims blocked nowhere and names no blocker; none was guessed.
- Actions: labels created in repo [see repo list above]; labels added [kind/bug, priority/normal, status/needs-triage, effort/m]; labels removed []; acceptance criteria appended yes (body was empty; the criteria section is now the whole body); census comment posted yes (verified latest).

### developing-today/MastodonFriendCheck#9 — secondary hotkeys

- Verdict: edited
- Live state: OPEN, created 2023-02-10, updated 2023-02-10. Labels before: []
- Strengths: title is a clear, small feature ask.
- Gaps: body completely empty — no list of which actions need secondary bindings; no acceptance criteria; no labels.
- Blockers: none.
- Actions: labels created in repo [see repo list above]; labels added [kind/feature, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes (body was empty; criteria section is now the whole body); census comment posted yes (verified latest).

### developing-today/MastodonFriendCheck#8 — copy-prompt autojump

- Verdict: edited
- Live state: OPEN, created 2023-02-10, updated 2023-02-10. Labels before: []
- Strengths: title is a clear, small feature ask (autojump after copy-prompt).
- Gaps: body completely empty — autojump destination and expected behaviour nowhere recorded; no acceptance criteria; no labels.
- Blockers: none.
- Actions: labels created in repo [see repo list above]; labels added [kind/feature, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes (body was empty; criteria section is now the whole body); census comment posted yes (verified latest).

## TOTALS

- assigned: 11
- audited: 11 (all live-verified firsthand: state, full body, labels, all comments)
- edited: 10 (scoop #9, #8, #7, #6, #5, #4; MastodonFriendCheck #11, #10, #9, #8 — body + labels)
- verified complete-as-is: 0
- not-edited: 1 — scoop #2 Dependency Dashboard (Renovate bot tracker; census comment only, by design)
- closed-since-enumeration: 0 (all 11 verified OPEN immediately before editing)
- labels created: scoop-developing-today 6, MastodonFriendCheck 9 (15 total)
- labels applied: 40 (10 issues × exactly one kind/_, one priority/_, one status/_, one effort/_); labels removed: 0 (no issue carried any label before)
- acceptance criteria appended: 10 (all except the Renovate dashboard)
- blockers recorded: 0 — no issue in this group names a concrete wait on a person, decision, external service, or another issue/PR; none was invented
- duplicate pairings: none found in the scoop repo (all seven asks distinct)
- census comments posted: 11 (exactly one per issue, verified as latest comment on each)
- stopped early: no — fleet gh was slow (~30–50s/call at peak) but never failed repeatedly; all writes completed and verified
