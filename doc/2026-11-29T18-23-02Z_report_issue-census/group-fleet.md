# Issue census 2026-11-29 — group fleet (dezren39/fleet)

## STOPPED EARLY — fleet gh channel failure

`fleet gh` worked at the start of the run (full label list ×2, live views of #35 and #36) and then failed repeatedly for the rest of the run:

- `fleet gh issue view 37` — GraphQL `context deadline exceeded` (3 separate attempts, incl. one after a 90s pause)
- `fleet gh issue view 38` — GraphQL `context deadline exceeded`
- `fleet gh api repos/dezren39/fleet/issues/37` (REST) — `context deadline exceeded`
- `fleet gh label list --limit 5` (final probe) — GraphQL `context deadline exceeded`

Every failing call also reported: `fleet gh: no cache daemon answered (tried 127.0.0.1:4802, 100.99.113.103:4802 … response read failed: Resource temporarily unavailable / Connection refused); resolving in-process`. This is not HTTP 403/429 rate-limit wording, but it is repeated failure of the only permitted GitHub channel, so per the census safety rule the run stopped rather than retrying in a loop. No edits and no census comments were attempted after the channel failed, because every edit must be preceded by a live re-verification that was no longer possible.

## Repo label-set note

dezren39/fleet does NOT carry the four-repo taxonomy families in full. Live label list (2026-11-29, via `fleet gh label list`, succeeded twice at run start): only `kind/bug` and `kind/ci` exist under kind/_; queue/queued, queue/claimed, queue/parked, queue/needs-review exist; there are NO priority/_, status/_, effort/_, area/_, app/_, source/_, work/_, roadmap/_, review/_ or meta/* labels in this repo. Other labels present: fleet-build-leg, stray-work, stray/needs-parent, audit-7, the audit:* series, plus GitHub defaults (bug, enhancement, documentation, duplicate, good first issue, help wanted, invalid, question, wontfix). Consequence for a re-run: every open issue in this repo is missing priority/* and status/* by construction — repairing that means first creating those label families in this repo (taxonomy names), not just editing issues. That was not done in this run because the channel failed before any write could be verified.

## Per-issue records

### #35 — fleet-build leg failing: nix

- Verdict: not-edited — concrete reason: live-audited, but `fleet gh` failed repeatedly before comments could be fetched, edits verified, or the census comment posted.
- Live state (verified at run start): OPEN, updatedAt 2026-11-29T11:58:01Z. Labels: audit-7, fleet-build-leg, kind/ci, stray-work.
- Body (verbatim, live): "The gated fleet-build variant's **nix** leg failed. This is the standing issue for this leg: later failures comment here instead of opening new issues, and the recovery is noted here too.\n\nFirst failing run: https://github.com/dezren39/fleet/actions/runs/41622856530"
- Strengths: unambiguous standing-issue model (later failures comment here, recovery noted here); first failing run linked as evidence; kind/ci present and correct.
- Gaps: no `## Acceptance criteria` section; no priority/* (family does not exist in this repo — see note above); no status/* / queue/* / work/* lifecycle label; no effort/* (family absent); no area/* / app/* (families absent; area/ci or area/nix would be the natural fit); comments not fetched (channel failure), so live claims / recorded blockers / recency of the failure could not be checked; blocker state therefore unverified — a standing leg-failure issue is by nature waiting on the next fleet-build run / the underlying nix leg failure, but that is not stated as a blocker in the body.
- Actions: none applied (channel failure). Recommended on re-run: create + add priority/high (a failing gated build leg), status/needs-triage or the queue equivalent this repo adopts, effort/m, area/ci; append Acceptance criteria (leg passes on a gated fleet-build run; recovery noted on this issue; first subsequent failing run re-opens the trail here).

### #36 — fleet-build leg failing: opencode

- Verdict: not-edited — concrete reason: same as #35.
- Live state (verified at run start): OPEN, updatedAt 2026-11-29T11:58:03Z. Labels: audit-7, fleet-build-leg, kind/ci, stray-work.
- Body (verbatim, live): "The gated fleet-build variant's **opencode** leg failed. This is the standing issue for this leg: later failures comment here instead of opening new issues, and the recovery is noted here too.\n\nFirst failing run: https://github.com/dezren39/fleet/actions/runs/41622856530"
- Strengths: same standing-issue model as #35; first failing run linked (same run 41622856530 as #35 — the legs share a first failing run, which is coherent); kind/ci present and correct.
- Gaps: identical pattern to #35 — no Acceptance criteria; no priority/_, status/_, effort/_, area/_/app/* (families absent in this repo); comments not fetched (channel failure), so claims/blockers/recency unverified; no blocker stated in the body.
- Actions: none applied (channel failure). Recommended on re-run: same label set as #35 (priority/high, status/needs-triage, effort/m, area/ci), Acceptance criteria appended (opencode leg passes on a gated fleet-build run; recovery noted here).

### #37 — fleet-build leg failing: code

- Verdict: not-edited — concrete reason: live view failed repeatedly (GraphQL context deadline exceeded, 1 attempt in the batch loop + the channel never recovered); only the enumeration snapshot was available, which is not a live audit.
- Snapshot (group file, NOT live-verified): labels audit-7, fleet-build-leg, kind/ci, stray-work; updatedAt 2026-11-29T11:57:59Z.
- Gaps (snapshot-level only): kind/ci present; no priority/* / status/* / effort/* in snapshot (families absent repo-wide); Acceptance criteria presence unverified (body never retrieved).
- Actions: none.

### #38 — fleet-build leg failing: zettel

- Verdict: not-edited — concrete reason: live view failed (GraphQL context deadline exceeded); only the enumeration snapshot was available.
- Snapshot (NOT live-verified): labels audit-7, fleet-build-leg, kind/ci, stray-work; updatedAt 2026-11-29T11:57:58Z.
- Gaps (snapshot-level only): as #37.
- Actions: none.

### #39 — fleet-build leg failing: openchamber

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before this issue's live view was attempted successfully; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): labels audit-7, fleet-build-leg, kind/ci, stray-work; updatedAt 2026-11-29T11:57:56Z.
- Gaps (snapshot-level only): as #37.
- Actions: none.

### #87 — sync-upstream cannot run on new org forks: app-id 5454422 vs fleet-app key, and the app isn't installed there

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before live view; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): labels audit-7, kind/bug, stray-work; updatedAt 2026-11-26T18:52:59Z.
- Gaps (snapshot-level only): kind/bug present and plausible for the title; no priority/* / status/* / effort/* in snapshot (families absent repo-wide); body, Acceptance criteria, comments and blocker state never retrieved. Title suggests a real blocker shape (GitHub App id/key mismatch + app not installed on new org forks) that a re-run should verify and record explicitly.
- Actions: none.

### #88 — fleet-build leg failing: build

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before live view; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): labels fleet-build-leg only — notably this leg issue lacks even kind/ci, audit-7 and stray-work that its sibling leg issues #35–#39 carry; updatedAt 2026-11-29T11:58:05Z.
- Gaps (snapshot-level only): missing kind/ci (present on all sibling leg issues); no priority/* / status/* / effort/* (families absent repo-wide); body / Acceptance criteria unverified.
- Actions: none. Recommended on re-run: add kind/ci at minimum to match siblings #35–#39.

### #127 — fleet actions exec start fails: invalid peer certificate UnknownIssuer on workflow dispatch

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before live view; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): labels audit-7, kind/bug, stray-work; updatedAt 2026-11-27T21:28:57Z.
- Gaps (snapshot-level only): kind/bug present and plausible; no priority/* / status/* / effort/* in snapshot (families absent repo-wide); body, Acceptance criteria, comments, blocker state never retrieved. Note for a re-run: per house doctrine, a certificate/UnknownIssuer failure seen only in a non-sandbox venue is a known false-green/false-red class — the body evidence needs checking against a genuinely sandboxed run before priority is judged.
- Actions: none.

### #128 — fleet-command: provision T1 commander credentials inside dispatched jobs

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before live view; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): NO labels at all; updatedAt 2026-11-26T22:28:16Z (same as creation — no label or body activity since filing, per snapshot timestamps).
- Gaps (snapshot-level only): completely unlabelled — no kind/* (kind/enhancement or kind/infrastructure would be candidates; neither exists in this repo except kind/bug and kind/ci, so a kind label may need creating), no priority/* / status/* / effort/*; body and Acceptance criteria never retrieved. This is the least-classified issue in the group on snapshot evidence.
- Actions: none.

### #133 — Dependency Dashboard

- Verdict: not-edited — concrete reason: `fleet gh` channel failed before live view; only the enumeration snapshot was available.
- Snapshot (NOT live-verified): NO labels; updatedAt 2026-11-29T11:30:51Z. Title is the standard Renovate Dependency Dashboard title — almost certainly a bot-maintained issue, in which case Acceptance criteria and most taxonomy families genuinely do not fit it; that judgement could not be confirmed live in this run.
- Gaps (snapshot-level only): unlabelled; whether any label/AC treatment is appropriate at all is unverified pending a live body read.
- Actions: none.

## TOTALS

- assigned: 10
- audited: 2 (#35, #36 — live view verified; comments not fetched due to channel failure, so even these are partial audits)
- edited: 0
- verified_complete: 0
- not_edited: 10 — #35, #36: live-audited but `fleet gh` failed repeatedly before comment fetch / edits / census comment could be done; #37, #38, #39, #87, #88, #127, #128, #133: live view never succeeded (GraphQL/REST context deadline exceeded), only the enumeration snapshot was available
- closed_since_enumeration: 0 (none observed; #37–#133 state could not be live-verified, so a closure since enumeration cannot be ruled out for them)
- labels_added_count: 0
- ac_appended_count: 0
- blockers_recorded_count: 0
- reprioritizations: none
- stopped_early: y — `fleet gh` failed repeatedly (GraphQL and REST `context deadline exceeded`; cache daemon at 127.0.0.1:4802 not answering / resource temporarily unavailable) after the first two live views; final probe (label list) also failed; stopped per the census safety rule instead of retrying in a loop. Re-run this group once the fleet gh cache daemon / GitHub API path is healthy.

---

# WAVE 2 — 2026-11-29 (full census, completed)

Wave 2 re-ran the whole group after the wave-1 `fleet gh` outage. The channel was healthy throughout (slow, ~20s per call, no 403/429 rate-limit errors; one label-create stream error on `priority/normal` succeeded on a single retry). Every issue was live-verified immediately before editing (state, body, labels, comments via `fleet gh issue view`), and every issue received exactly one `Issue census — 2026-11-29` comment. No issue had a prior 2026-11-29 census comment from a parallel lane. No issue was closed, and no closing keywords were used anywhere.

## Label families created in dezren39/fleet (19 labels)

Created via `fleet gh label create`, using the shared taxonomy names with the canonical colors/descriptions read live from developing-today/code (the taxonomy file gives colors only for roadmap/*):

- priority/: `priority/critical` (#b60205), `priority/high` (#ededed), `priority/normal` (#ededed), `priority/low` (#cfd3d7)
- status/: `status/needs-triage` (#ededed), `status/triaged` (#0e8a16), `status/in-progress` (#0e8a16), `status/blocked` (#f9d0c4), `status/parked` (#5319e7), `status/needs-review` (#d876e3)
- effort/: `effort/s` (#ededed), `effort/m` (#ededed), `effort/l` (#0284c7)
- kind/: `kind/enhancement` (#ededed), `kind/feature` (#a2eeef), `kind/chore` (#cfd3d7), `kind/design` (#5319e7), `kind/docs` (#0075ca), `kind/infrastructure` (#0052cc)

Verified present afterwards via `fleet gh label list`. (Pre-existing: kind/bug, kind/ci, queue/queued|claimed|parked|needs-review.)

## Per-issue records (wave 2)

### #35 — fleet-build leg failing: nix

- Live: OPEN; labels audit-7, fleet-build-leg, kind/ci, stray-work; 98 comments, latest 2026-11-29 "Leg green again" (run 46257592445); only 3 failure comments in the trail.
- Strengths: standing-issue model (failures comment here, recovery noted here); first failing run linked (41622856530); kind/ci correct.
- Gaps: no Acceptance criteria; no priority/status/effort (families absent until this wave).
- Actions: added priority/high (initial set), status/triaged, effort/m; appended `## Acceptance criteria` (original body verbatim above it); census comment posted. Blockers: none — event-driven tracker, waiting on the next gated run is its normal mode.

### #36 — fleet-build leg failing: opencode

- Live: OPEN; same labels as #35; 98 comments, latest green (run 46257592445); 2 failure comments.
- Strengths/gaps/actions: identical pattern to #35 — added priority/high (initial set), status/triaged, effort/m; AC appended; census comment posted; no blocker.

### #37 — fleet-build leg failing: code

- Live: OPEN (wave 1 could not verify this one); same labels; 98 comments, latest green (run 46257592445); 2 failure comments.
- Actions: same as #35 — priority/high (initial set), status/triaged, effort/m; AC appended; census comment posted; no blocker.

### #38 — fleet-build leg failing: zettel

- Live: OPEN; same labels; 98 comments, latest green (run 46257592445); 2 failure comments.
- Actions: same as #35 — priority/high (initial set), status/triaged, effort/m; AC appended; census comment posted; no blocker.

### #39 — fleet-build leg failing: openchamber

- Live: OPEN; same labels; 98 comments, latest green (run 46257592445); 2 failure comments.
- Actions: same as #35 — priority/high (initial set), status/triaged, effort/m; AC appended; census comment posted; no blocker.

### #88 — fleet-build leg failing: build

- Live: OPEN; labels fleet-build-leg ONLY (snapshot flag confirmed: no kind/ci); 69 comments (29 failure, 43 green), latest 2026-11-29 is a FAILURE (run 46257592445) — the only leg currently failing.
- Strengths: same standing-issue model; first failing run linked (42961292170); rich evidence trail.
- Gaps: missing kind/ci (siblings all carry it) and the audit-7/stray-work programme labels its siblings carry (noted in the census comment, not added — taxonomy labels were the census fix); no AC; no priority/status/effort.
- Actions: added kind/ci, priority/high (initial set — actively failing leg), status/triaged, effort/m; AC appended (original body verbatim); census comment posted. Blocker: none external — the leg's own build failure is the work item, tracked here by design.

### #87 — sync-upstream cannot run on new org forks

- Live: OPEN; labels audit-7, kind/bug, stray-work; 3 comments, all read in full.
- Strengths: exemplary body — live proof (run 42328445423, 401 JWT decode), both stacked causes (app-id 5454422 vs fleet-app 5612056 key mismatch; neither app installed on ~100 new org forks), three costed options. Real progress landed: PR #101 (2026-11-23) scoped sync-upstream to the two App-mirror forks; central sync-forks push keeps all forks current (102/102).
- Gaps: no AC section; no priority/status/effort; remaining blocker stated only in comments.
- Actions: added priority/normal (initial set — forks stay current via central push, so not urgent), status/blocked, effort/l; appended `## Acceptance criteria` + `## Blockers` (original body verbatim above them); census comment posted.
- Blocker recorded: App backstop cannot extend to new org forks — neither app installed there, installs browser/sudo-gated; the remaining item is the install-track decision on developing-today/code#6645, not workflow code.
- Priority: initial set priority/normal (no prior priority label existed).

### #127 — fleet actions exec start fails: UnknownIssuer on workflow dispatch

- Live: OPEN; labels audit-7, kind/bug, stray-work; 2 comments, read in full.
- Strengths: precise report (exact command/error, gh-works discriminator, workaround recorded); ownership established 2026-11-27 by lane 1522-H — twin of developing-today/code#15575, defect already fixed in source (code PR #15841 merged 2026-11-27, follow-on PR #16190 merged 2026-11-27).
- Gaps: no AC; no priority/status/effort; blocker (deployment lag) only in a comment.
- Actions: added priority/normal (initial set — workaround exists, fix merged), status/blocked, effort/s; appended `## Acceptance criteria` + `## Blockers` (original body verbatim); census comment posted.
- Blocker recorded: seats still run pre-fix binary 0.1.0-dev+g74eee89 (last checked 2026-11-27); remaining work is deploying a post-#15841 binary to sandbox seats + live re-verification, tracked with code#15575.

### #128 — fleet-command: provision T1 commander credentials inside dispatched jobs

- Live: OPEN; NO labels at all (snapshot flag confirmed); 0 comments — never triaged since filing 2026-11-26.
- Strengths: one of the best-specified issues in the repo — reproduced failure (code#15651, run 45855714319), tight T1-only slice with T2/T3 explicitly out of scope, full `## Acceptance criteria` already in the body including credential-hygiene rules.
- Gaps: completely unlabelled; no priority/status/effort; never triaged.
- Actions: added kind/feature, priority/normal (initial set), status/needs-triage, effort/m; body unchanged (AC already complete); census comment posted. Blockers: none evident — ready for triage/scheduling.

### #133 — Dependency Dashboard (Renovate)

- Live: OPEN; no labels; 0 comments. Body read live: standard Renovate Dependency Dashboard — "This repository currently has no open or pending branches", detected dependencies listed (devcontainer features, GitHub Actions across the repo's workflows).
- Judgement: genuinely does not fit AC/labels — it is a bot-maintained tracker Renovate rewrites itself; there is no human ask to accept against, and kind/priority/status/effort labels would be routing noise on an issue nobody triages or claims. Left unlabelled deliberately.
- Actions: no body or label edits; census comment posted recording the verdict and the reasoning (including the note that any future pending branches still don't make this a work issue — the spawned PRs are the work items).

## TOTALS — WAVE 2

- assigned: 10
- audited: 10 (all live-verified: state, body, labels, comments)
- edited: 9 (#35, #36, #37, #38, #39, #88, #87, #127, #128 — labels and/or body)
- verified_complete: 0 (no issue needed zero census attention; #133 was verified fit-for-purpose as a bot tracker but is counted under not_edited because its only census artefact is the comment)
- not_edited: 1 — #133: Renovate Dependency Dashboard; body/label edits do not fit a bot-maintained issue by design; census comment posted with the reasoning
- closed_since_enumeration: 0 (all 10 verified OPEN immediately before editing)
- labels_added_count: 29 (per-issue label applications: legs #35–#39 3 each = 15; #88 4; #87 3; #127 3; #128 4; #133 0) — plus 19 label definitions created in the repo (see list above)
- ac_appended_count: 8 (#35, #36, #37, #38, #39, #88, #87, #127; #128 already had complete AC; #133 not applicable)
- blockers_recorded_count: 2 (#87 — install-track decision on code#6645; #127 — post-fix binary deployment to seats, tracked with code#15575)
- reprioritizations: none — no issue in this repo had a prior priority/* label (the family did not exist); every priority label set in this wave is an initial set, recorded as such per issue above
- two-band-or-larger moves: none
- needs-Drew items: #87 — the App-install decision for the ~100 new org forks (already tracked on developing-today/code#6645; not urgent, forks stay current via the central push)
- stopped_early: n
