# Issue census — group darwin-nix (dezren39/darwin-nix) — 2026-11-29

## Channel status

`fleet gh` (the only permitted GitHub channel) worked at the very start of the
run — live views + comments for #11 and #372 completed ~14:03–14:06 CST — and
then failed repeatedly for the rest of the run: every call reported
`fleet gh: no cache daemon answered (tried 127.0.0.1:4802, 100.99.113.103:4802 …
Resource temporarily unavailable / Connection refused); resolving in-process`,
followed by `context deadline exceeded` (GraphQL and REST alike) or
`unexpected EOF`. Failures observed, all on dezren39/darwin-nix: issue view #11
×3 GraphQL + REST fallback, bulk issue list ×2, bulk comment list ×2, single
REST view #2356 ×1, single view #11 timing probe ×1 — spanning ~14:10–14:50 CST.
This is not HTTP 403/429 rate-limit wording, but it is repeated failure of the
only permitted channel, so per the census safety rule the run stops rather than
retrying in a loop. No edits and no census comments were attempted, because
every edit must be preceded by a live re-verification that was not possible.
(The two live fetches that did succeed, #11 and #372, were lost when an early
parallel-fetch scratch directory was cleaned; their label sets are confirmed by
the enumeration snapshot, which matched live at fetch time for those two, but
their bodies/comments are not quoted here because the files no longer exist.)

Per-issue entries below are therefore SNAPSHOT-level (enumeration file
`groups/group-darwin-nix.json`, enumerated 2026-11-29 ~13:56 CST) unless marked
live-verified. Snapshot-level gaps are label-family gaps only; Acceptance
criteria presence, body quality, blockers, and comment context are UNVERIFIED
for every issue and are called out as such. Recommended fixes are recorded for
the re-run.

## Per-issue records

### #11 — Dependency Dashboard

- Verdict: not-edited — concrete reason: fleet gh channel failure (see header); live re-verification before any edit was impossible.
- Snapshot labels: queue/exempt only.
- Strengths: queue/exempt correctly keeps this Renovate bot dashboard out of the work queue; it is a standing bot-maintained dashboard, not a work item.
- Gaps (snapshot): no kind/_, no priority/_, no status/* beyond queue/exempt; body/AC/comments unverified (live fetch succeeded once at run start but the file was lost in scratch cleanup — see header). As a bot dashboard, Acceptance criteria are not really applicable; the census comment on re-run should say so rather than appending AC.
- Actions: none. Recommended on re-run: add kind/infrastructure + priority/low for taxonomy completeness (or record a deliberate exemption), post census comment noting bot-dashboard nature.

### #372 — Task: finish the Datadog MCP OAuth sign-in

- Verdict: not-edited — concrete reason: fleet gh channel failure; live re-verification before any edit was impossible.
- Snapshot labels: effort/s, kind/infrastructure, meta/enriched, priority/normal, queue/blocked, source/human, status/blocked, task/small-fix, user/review, work/assigned.
- Strengths: full taxonomy signal — kind, priority, effort, source, status + queue lifecycle all present and mutually consistent (blocked in both families); user/review correctly marks the human-in-the-loop OAuth step.
- Gaps (snapshot): no app/_/area/_ label; blocker is implied (OAuth sign-in needs Drew's interaction) and status/blocked + queue/blocked record it at label level; whether the body states the blocker explicitly is unverified. AC presence unverified.
- Actions: none. Recommended on re-run: verify blocker text in body, add area/* if a fitting one exists, append AC if missing (OAuth flow completes; Datadog MCP responds through mcpx; sign-in persists across restart).

### #373 — Investigate: free disk space keeps dropping fast between cleans

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, epic/storage, kind/infrastructure, meta/enriched, priority/high, source/human, user/escalated. NO status/* and NO queue/_/work/_ lifecycle label.
- Strengths: kind, priority, effort, source all present; priority/high is defensible for a disk that keeps filling (fleet-stalling risk on the laptop).
- Gaps (snapshot): missing lifecycle label (status/needs-triage would fit an unstarted investigation); no app/_/area/_; AC presence, blocker state, and comment context unverified. Related to #659 (same disk-space theme, epic/storage) — cross-link worth recording on re-run.
- Actions: none. Recommended on re-run: add status/needs-triage, cross-link #659, append AC if missing (root cause identified with measurements; growth rate explained; a fix or monitoring issue filed for the cause).

### #656 — just switch has not completed since gen 304 (2026-10-19); three later attempts registered a generation but never activated it

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, epic/fleet-orchestration, kind/bug, meta/enriched, priority/normal, queue/blocked, source/human, status/blocked, user/escalated, user/review, work/assigned.
- Strengths: title is an exemplary bug title — symptom, since-when, and the precise failure mode (generation registered, never activated); full label signal; blocked recorded in both status and queue families.
- Gaps (snapshot): carries BOTH user/escalated and user/review — per taxonomy rule 4 the flow swaps user/review → user/escalated, so holding both is stale-label drift worth cleaning on re-run; no app/_/area/_; AC presence unverified. Priority note: a switch that has not completed since 2026-10-19 is arguably priority/high rather than normal — but it is also status/blocked + user/escalated, so reprioritization should be decided with the blocker context from comments, which could not be fetched.
- Actions: none. Recommended on re-run: read comments for the recorded blocker, remove stale user/review if user/escalated is the live state, consider priority/normal → priority/high with reason, append AC if missing (just switch completes and activates a new generation; three-attempt failure mode explained).

### #659 — reliability #1: disk space — ~/.local/share/opencode/tmp grows without bound, old DB backups never pruned

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, epic/storage, kind/infrastructure, meta/enriched, priority/normal, source/human, task/triage. NO status/* / queue/* / work/* lifecycle label.
- Strengths: title names the exact paths and both failure modes (unbounded tmp growth, unpruned DB backups) — a picker-up can start without archaeology; kind/priority/effort/source present.
- Gaps (snapshot): missing lifecycle label; no app/_/area/_; sibling of #373 (same epic/storage) — cross-link unrecorded at label level; AC presence unverified.
- Actions: none. Recommended on re-run: add status/needs-triage, cross-link #373, append AC if missing (tmp growth bounded by a prune/retention mechanism in the Nix config; old DB backups pruned on a stated retention; disk usage verified stable over a stated window).

### #672 — Tracking: resolve the 2026-10-19 reliability review findings, wire all 18 MCP servers through mcpx, fix deploy interruptions

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/l, epic, epic/mcpx, meta/enriched, priority/normal, source/human, task/triage. NO kind/_, NO status/_ / queue/* / work/* lifecycle label.
- Strengths: effort/l honestly sized for a tracking epic; epic/mcpx ties it to its program.
- Gaps (snapshot): missing kind/* (kind/infrastructure fits) and any lifecycle label; meta/epic is absent even though this is plainly an epic/tracking issue (children/sub-issue linkage unverified — body never retrieved); AC presence unverified. Per the sub-issue standard, a tracking parent should carry meta/epic and formal sub-issues; that check needs the live body.
- Actions: none. Recommended on re-run: add kind/infrastructure + status/needs-triage + meta/epic (after verifying the body is an epic breakdown), verify sub-issue registration, append AC if missing.

### #973 — Backport all SaaS deploys into nix run flake commands

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/l, epic, epic/saas-service, kind/infrastructure, meta/enriched, meta/epic, priority/normal, source/human, task/triage. NO status/* / queue/* / work/* lifecycle label.
- Strengths: meta/epic present; children exist and are cross-referenced (#1393, #1394, #1395 all name epic #973 in their titles); kind/priority/effort/source present.
- Gaps (snapshot): missing lifecycle label; whether the children are formal GitHub sub-issues (vs title references only) unverified; AC presence unverified.
- Actions: none. Recommended on re-run: add status/needs-triage (or status/in-progress if children are actively moving), verify sub-issue registration for #1393/#1394/#1395, append AC if missing (every SaaS deploy from the pre-flake set is reachable as a nix run flake app; old deploy path retired or documented as fallback).

### #1393 — deploy-openchamber + deploy-mcpx: flake deploy apps for the store-pinned services (epic #973)

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/s, epic/fleet-orchestration, kind/infrastructure, priority/normal, queue/parked, status/in-progress, status/parked, work/assigned.
- Strengths: kind/priority/effort present; parent epic named in the title; work/assigned names a holder.
- Gaps (snapshot): CONFLICTING status labels — status/in-progress and status/parked both present, with queue/parked agreeing with parked; the in-progress label is the stale one on the snapshot evidence (updated 2026-11-28, possibly by a live lane — a re-run must check comments before touching it, per the census live-lane caution); no source/* label; AC presence unverified.
- Actions: none. Recommended on re-run: check recent comments for live lane work first; if parked is the live state, remove status/in-progress; add source/* if the filer is determinable; append AC if missing (both deploy apps exist in the flake, run --dry-run/--help cleanly, and are documented against epic #973's list).

### #1394 — deploy-proxies: one flake deploy app for the provider proxy set (epic #973)

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/s, epic/fleet-orchestration, kind/infrastructure, priority/normal, queue/blocked, status/blocked, user/escalated. (Snapshot in the group file shows effort/s present.)
- Strengths: kind/priority/effort present; blocked consistent across status + queue; parent epic named in title.
- Gaps (snapshot): no source/_; no work/_ holder; what it is blocked on is not visible at label level — body/comments unverified; AC presence unverified.
- Actions: none. Recommended on re-run: read comments to name the blocker in the census comment (and in a Blockers body section if AC is also appended); append AC if missing (single deploy app covers the provider proxy set enumerated in the issue; each proxy deploys or reports why not).

### #1395 — deploy-pm-stack: flake deploy app for aggregator/projector/tunnel/ready-for-agent (epic #973)

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/l, epic/pm-stack, kind/infrastructure, priority/normal, queue/blocked, source/creator, status/blocked, task/triage.
- Strengths: title enumerates the exact component set (aggregator/projector/tunnel/ready-for-agent); kind/priority/effort/source present; blocked consistent.
- Gaps (snapshot): blocker identity unverified (body/comments never retrieved); no work/* holder; AC presence unverified. Note epic/pm-stack here vs epic/fleet-orchestration on its siblings #1393/#1394 — may be deliberate (pm-stack program) or drift; re-run should check against #973.
- Actions: none. Recommended on re-run: record the blocker explicitly, append AC if missing (deploy app brings up all four named components; health/readiness of each is observable after deploy).

### #1777 — Declare rustdesk + rd-picker-autogrant units (hand-installed on amd; from code#2775) — staged, never kill the running service

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, epic/fleet-orchestration, kind/infrastructure, meta/enriched, priority/normal. NO status/* / queue/* / work/_, NO source/_.
- Strengths: title carries its own safety constraint (staged; never kill the running service) and its provenance (hand-installed on amd; from code#2775) — exactly what a picker-up needs; kind/priority/effort present.
- Gaps (snapshot): missing lifecycle label and source/*; AC presence unverified.
- Actions: none. Recommended on re-run: add status/needs-triage + source/human (provenance is a human-filed follow-up), append AC if missing (both units declared in the Nix config; running rustdesk service untouched throughout; units survive a switch).

### #1871 — Scheduled Bolt — dezren39/darwin-nix

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/xs, kind/infrastructure, meta/enriched, priority/low, source/dispatch, status/needs-triage.
- Strengths: complete minimum signal (kind + priority + status + effort + source); priority/low right for a scheduled-suggestions artifact.
- Gaps (snapshot): no app/_/area/_; body quality/AC unverified — scheduled Bolt/Suggestions issues are periodic digest artifacts, and whether AC applies is a re-run judgment.
- Actions: none. Recommended on re-run: verify body, post census comment; label work likely already complete.

### #1883 — Scheduled Suggestions — dezren39/darwin-nix

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: source/dispatch, work/assigned only.
- Strengths: source present; work/assigned names a holder.
- Gaps (snapshot): NO kind/_, NO priority/_, NO status/_, NO effort/_ — the thinnest label set in the group alongside #1889; AC/body unverified.
- Actions: none. Recommended on re-run: add kind/infrastructure, priority/low (matching sibling #1871), status/needs-triage, effort/xs if the body is the usual digest size.

### #1889 — Scheduled Bolt — dezren39/darwin-nix

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: source/dispatch, work/assigned only.
- Strengths: source present; work/assigned names a holder.
- Gaps (snapshot): same as #1883 — no kind/_, priority/_, status/_, effort/_; body unverified.
- Actions: none. Recommended on re-run: same label set as #1883 (kind/infrastructure, priority/low, status/needs-triage, effort/xs), matching #1871's pattern.

### #1895 — Scheduled Suggestions — dezren39/darwin-nix

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/l, meta/enriched, priority/normal, source/dispatch. NO kind/_, NO status/_.
- Strengths: priority + effort + source present.
- Gaps (snapshot): missing kind/* and lifecycle label; effort/l on a Scheduled Suggestions digest is suspicious next to #1871's effort/xs for the same artifact class — re-run should read the body before trusting either; AC unverified.
- Actions: none. Recommended on re-run: add kind/infrastructure + status/needs-triage; sanity-check effort/l against the body and correct to effort/xs if it is a routine digest (record old→new).

### #2013 — main-broken: dezren39/darwin-nix flake packages build @6af58a6 — nix build (aarch64-darwin) cai-claude-apim-proxy

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: kind/ci, main-broken, meta/enriched, priority/critical, queue/blocked, status/blocked, work/assigned. NO effort/_, NO source/_.
- Strengths: title carries commit, target, and architecture; priority/critical + main-broken consistent with its siblings; blocked consistent.
- Gaps (snapshot): missing effort/* and source/* (siblings #2047/#2082 carry source/dispatch — this one was likely filed by the same dispatcher); this is one of THREE open main-broken issues for the same target (cai-claude-apim-proxy) at different commits (#2013 @6af58a6, #2047 @f196d33, #2082 @243bbb9) — on re-run, check whether the newest supersedes the older two and cross-link them (never close; just link and note supersession in the census comments); AC presence unverified.
- Actions: none. Recommended on re-run: add source/dispatch + effort/m (sibling-consistent), cross-link #2047/#2082, append AC if missing (flake packages build passes on aarch64-darwin at current main; the cai-claude-apim-proxy failure is gone or re-filed at the new commit).

### #2047 — main-broken: dezren39/darwin-nix flake packages build @f196d33 — nix build (aarch64-darwin) cai-claude-apim-proxy

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, kind/ci, main-broken, meta/enriched, priority/critical, queue/blocked, source/dispatch, status/blocked, user/escalated.
- Strengths: complete label signal; title carries commit/target/arch.
- Gaps (snapshot): middle member of the #2013/#2047/#2082 same-target series — supersession cross-links unverified; AC presence unverified.
- Actions: none. Recommended on re-run: cross-link the series, note which commit is newest, append AC if missing (same shape as #2013).

### #2082 — main-broken: dezren39/darwin-nix flake packages build @243bbb9 — nix build (aarch64-darwin) cai-claude-apim-proxy

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/m, kind/ci, main-broken, meta/enriched, priority/critical, queue/queued, source/dispatch, status/needs-triage.
- Strengths: complete label signal; newest of the three same-target main-broken issues (@243bbb9, created 2026-11-23).
- Gaps (snapshot): status/needs-triage + queue/queued while its older siblings sit blocked — the series' state story is inconsistent across the three issues and needs one reconciling pass (comments unverified); AC presence unverified.
- Actions: none. Recommended on re-run: reconcile the series (link all three, state on each which is the live one), append AC if missing.

### #2234 — main-broken: dezren39/darwin-nix flake checks build @ca11035 — nix build (aarch64-darwin) mcpx-agent-restart

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/s, kind/ci, main-broken, meta/enriched, priority/critical, queue/parked, source/dispatch, status/in-progress, status/parked, work/assigned.
- Strengths: kind/priority/effort/source complete; title carries commit/target/arch; updated 2026-11-29T03:43Z — recently touched, likely a live lane (census caution applies).
- Gaps (snapshot): CONFLICTING status/in-progress + status/parked (queue/parked agrees with parked) — same drift pattern as #1393; sibling #2312 is the same target (mcpx-agent-restart) at a newer commit — cross-link needed; AC presence unverified.
- Actions: none. Recommended on re-run: check comments for the live lane first and do not disturb its in-flight fix; cross-link #2312; clean the stale status label only if the lane's own state is clear; append AC if missing (flake checks build passes on aarch64-darwin at current main).

### #2240 — ci-fix: flake checks build failing on fix/2236-lsof-diagnostic-exit1

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: effort/s, kind/ci, meta/enriched, priority/normal, queue/parked, source/dispatch, status/parked.
- Strengths: complete, mutually consistent label signal (parked in both families); title names the failing branch, which ties it to its parent work (branch fix/2236-lsof-diagnostic-exit1, cf. #2234's checks-build family).
- Gaps (snapshot): no app/_/area/_; whether the branch still exists / the parent work landed is unverified (body/comments never retrieved); AC presence unverified.
- Actions: none. Recommended on re-run: verify branch/parent state from comments, append AC if missing (flake checks build passes on the named branch or its successor; branch merged or deleted).

### #2312 — main-broken: dezren39/darwin-nix flake checks build @189700f — nix build (aarch64-darwin) mcpx-agent-restart

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: area/nix, effort/m, kind/ci, main-broken, meta/enriched, priority/critical, queue/queued, source/dispatch, status/needs-triage.
- Strengths: the most completely labelled main-broken in the group (includes area/nix); newest mcpx-agent-restart failure (@189700f, created 2026-11-28; updated 2026-11-29T08:43Z — after enumeration it was still being touched).
- Gaps (snapshot): cross-link to #2234 (same target, older commit) unrecorded at label level; AC presence unverified.
- Actions: none. Recommended on re-run: cross-link #2234, append AC if missing (flake checks build passes on aarch64-darwin at current main; mcpx-agent-restart failure gone or re-filed at new commit).

### #2315 — Ship fleet git-credential to the laptop seat and switch its git credential config (code#16577 follow-up)

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: area/nix, effort/s, kind/feature, meta/enriched, priority/normal, source/fleet-monitor, status/needs-triage.
- Strengths: title states the deliverable, the destination (laptop seat), and the provenance (code#16577 follow-up); area + effort + source + status all present.
- Gaps (snapshot): kind/feature is not in the taxonomy's kind list (bug, ci, docs, enhancement, test, security, performance, refactor, infrastructure, question) — kind/enhancement is the taxonomy name; the live repo may have coined kind/feature deliberately, which a re-run should verify against the repo label list before changing anything; AC presence unverified.
- Actions: none. Recommended on re-run: verify kind/feature vs kind/enhancement against the live label set, append AC if missing (git-credential shipped to the laptop seat; the seat's git credential config points at it; a credentialed git operation from the seat succeeds).

### #2352 — amd-6: openchamber systemd launcher points at a deleted /tmp target — service will not survive a reboot

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: area/nixos, effort/m, kind/bug, meta/enriched, priority/high, source/dispatch, status/needs-triage.
- Strengths: complete label signal; title is a model bug title (host, component, root cause, consequence); priority/high fits a service that dies on reboot. Created 2026-11-29T10:03Z and updated 13:34Z — fresh and active.
- Gaps (snapshot): AC presence unverified (body never retrieved); no queue/_/work/_ label yet, consistent with needs-triage.
- Actions: none. Recommended on re-run: append AC if missing (launcher ExecStart points at a durable, Nix-managed target; openchamber service starts cleanly after a reboot or a simulated target-missing check; no /tmp paths remain in the unit).

### #2353 — laptop-autocommit: add a conflict-marker guard before the commit (hatch-personal#86 laptop half)

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: area/nix, area/scripts, effort/m, kind/enhancement, meta/enriched, priority/high, source/dispatch, status/needs-triage.
- Strengths: complete label signal with two precise area labels; kind/enhancement is the correct taxonomy kind; title names the mechanism, the insertion point (before the commit), and the cross-repo provenance (hatch-personal#86 laptop half).
- Gaps (snapshot): AC presence unverified; cross-repo sibling (the hatch-personal half) linkage is title-only until the body is read.
- Actions: none. Recommended on re-run: append AC if missing (autocommit refuses or skips a tree containing conflict markers; a marked tree produces a loud signal, not a commit; clean trees commit as before).

### #2356 — Antigravity ACP lane stack: durable Nix module for bridge/keeper/auth-verify units + boot auth persistence

- Verdict: not-edited — concrete reason: fleet gh channel failure.
- Snapshot labels: NONE — zero labels, the only completely unlabelled issue in the group. Created 2026-11-29T13:50Z, minutes before enumeration, so this is fresh-filing lag, not neglect.
- Strengths: title is specific and complete (deliverable = durable Nix module; scope = bridge/keeper/auth-verify units + boot auth persistence).
- Gaps (snapshot): every taxonomy family missing — kind, priority, status, effort, source, area/app; AC presence unverified (body never retrieved).
- Actions: none. Recommended on re-run: add kind/infrastructure, priority/normal, status/needs-triage, area/nix, effort/l (multi-unit module + auth persistence is multi-day class; verify against body), source/* per filer; append AC if missing (module declares all three units; auth persists across reboot; units start at boot without manual steps).

## TOTALS

- assigned: 25
- audited: 0 fully live-audited (2 live-fetched at run start — #11, #372 — files lost in scratch cleanup; 25 snapshot-level label audits recorded above; 0 completed to census standard)
- edited: 0
- verified_complete: 0
- not_edited: 25 (each with the same concrete reason: fleet gh channel failure — repeated `context deadline exceeded` after cache-daemon failure, ~14:10–14:50 CST; live re-verification required before any edit was impossible)
- closed_since_enumeration: 0 confirmed (states could not be re-verified live after ~14:06 CST; all 25 were OPEN at enumeration 13:56 CST)
- labels_added_count: 0
- ac_appended_count: 0
- blockers_recorded_count: 0
- reprioritizations: none (two candidates noted for re-run, neither applied: #656 priority/normal → priority/high candidate pending blocker context; #1895 effort/l → effort/xs candidate pending body check — effort, not a priority band move; NO two-band-or-larger priority moves)
- stopped_early: y — fleet gh, the only permitted GitHub channel, failed repeatedly (context deadline exceeded on GraphQL + REST, cache daemon unreachable) from ~14:10 CST onward; per the census safety rule the run stopped instead of retrying in a loop. No rate-limit (403/429) wording was ever returned.

## Needs Drew personally

- None identified. (The channel failure itself is fleet infrastructure, not a Drew decision; #372's Datadog OAuth and #656's escalated blocker already carry user/* labels from before the census.)

## Re-run recipe

Re-run this group when `fleet gh issue view 11 --repo dezren39/darwin-nix`
succeeds twice in a row. Per-issue recommended fixes are listed under each
entry above; the highest-value items are: #2356 (zero labels), #1883/#1889
(kind/priority/status/effort all missing), #1393/#2234 (conflicting
status/in-progress + status/parked), #2013/#2047/#2082 (same-target main-broken
series cross-linking), #672/#973/#659/#373 (missing lifecycle/kind labels).

---

# WAVE 2 — 2026-11-29 (second census pass, this seat)

## Channel + method

`fleet gh` worked throughout this pass (slow, ~10–30 s per call; no 403/429
rate-limit responses; occasional cache-daemon retries inside the driver
scripts succeeded). All 25 issues were re-verified live firsthand: full body,
labels, and recent comments fetched in one GraphQL sweep
(`wave2-darwin/live.json`), the repo's live label set was read (171 labels),
and every edit was preceded by an immediate per-issue re-verification of
state + labels inside the apply script.

## Headline finding: the group was already censused twice today

Every one of the 25 issues already carried TWO 2026-11-29 census notes when
this pass read them — the Xaltha seat (~14:07Z) and the Felix lane
(~14:25–14:36Z) — and those passes had already applied most of wave 1's
pre-written fixes: #11 +priority/low; #672 +kind/chore and native blocked_by
edges to #656/#659; #973's child #1395 +blocked_by edges to #1393/#1394;
#1883 +priority/low +kind/chore; #1889 +priority/low +kind/performance;
#1895 +kind/chore and priority normal → low; #2013 +effort/s; #2082
status/needs-triage → status/blocked; #2234 −status/in-progress (conflict
resolved) +blocked_by edge to developing-today/code#16312; #2312
−status/needs-triage +status/parked; #2315 −status/needs-triage
+status/blocked; #2352 −status/needs-triage +status/blocked; #2356 labels
completed from zero (kind/infrastructure, priority/normal, area/nix,
effort/m). #1393's status conflict was likewise already resolved (live:
status/parked only). Per the wave-2 brief, this pass did NOT duplicate those
verdicts: each issue got one short wave-2 comment recording only residual
findings, and only the residual fixes below were applied.

## Per-issue records (wave 2)

### #11 — Dependency Dashboard

- Strengths: Renovate bot dashboard; queue/exempt correct; four prior triages concur it is not a work item.
- Gaps: none actionable. kind/* deliberately not stamped on a bot dashboard (Felix note documents the call); AC not applicable to a bot-maintained body.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #372 — Task: finish the Datadog MCP OAuth sign-in

- Strengths: small, concrete, fully specified; AC in body; blocked recorded in both status + queue families; user/review marks the attended step.
- Gaps: none unrecorded. Blocker on record: standing switch on amd must land the datadog entry in the mcpx config, then the interactive OAuth needs an attended browser session.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #373 — Investigate: free disk space keeps dropping fast between cleans

- Strengths: investigation complete with attribution correction; fixes merged (developing-today/code PRs #8562/#8563); priority/high kept by the Felix lane with reason recorded.
- Gaps: no status/* label — left as-is: user/escalated carries the state, per the earlier lanes' documented approach. Sole remainder is a hands item (24h free-space re-measurement on the Mac), named in today's notes; sibling #659 cross-referenced there.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #656 — just switch has not completed since gen 304

- Strengths: exemplary bug title; full label signal; blocker (Drew's attended `just switch` on the Mac) on record and twice re-verified before today.
- Gaps: dual user/review + user/escalated noted and deliberately left — the 2026-11-17 thread note uses user/review as the review marker while the escalation stands. Priority: the wave-1 candidate normal → high was considered and deliberately declined by the Felix lane today (escalation labels already carry the urgency; Drew's Mac, not fleet production) — settled on record, not re-litigated.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #659 — reliability #1: disk space (opencode tmp growth, DB backups)

- Strengths: repo scope done and evidenced in-thread (retention PRs #1063/#1411, tmp sweep, prune-report PR #1419; deletion-policy decision answered 2026-11-12).
- Gaps: no status/* — deliberately not forced (Felix lane documented that the thread record carries the Mac-gated state precisely). Remainder: Mac-side first dry-run report; sibling #373 cross-referenced in today's notes.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #672 — Tracking: 2026-10-19 reliability review findings / mcpx wiring

- Strengths: honest effort/l; native blocked_by edges to its two open children (#656, #659) added by the Felix lane today; 12 of 14 children closed per the Xaltha note.
- Gaps found by wave 2: meta/epic missing on a plain tracking epic (sibling epic #973 carries it; the parent-epic standard calls for it).
- Actions: added `meta/epic` (re-verified OPEN immediately before the edit). No status/* forced — children carry the state. Wave-2 residual comment posted.

### #973 — Backport all SaaS deploys into nix run flake commands (epic)

- Strengths: meta/epic present; fully decomposed into #1393/#1394/#1395, each carrying its own gate; #1395's blocked_by edges added today.
- Gaps: no status/* — deliberately not forced (children's statuses carry the state, Felix lane documented).
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #1393 — deploy-openchamber + deploy-mcpx (epic #973)

- Strengths: both deploy apps landed (PR #2184 merged); AC in body; gate (scheduled laptop window for clean-state E2E) on record.
- Gaps: wave 1's status conflict (in-progress + parked) already resolved before this pass — live labels carry status/parked only, matching queue/parked. Remaining gap: no source/* (the taxonomy minimum signal includes one).
- Actions: added `source/human` (filer of record; re-verified OPEN immediately before the edit). Wave-2 residual comment posted.

### #1394 — deploy-proxies (epic #973)

- Strengths: status/blocked + queue/blocked + user/escalated mutually consistent; AC in body.
- Gaps: no source/* — the only missing family. Blocker identity is on record: one Drew confirmation on the deploy install mechanism (thread contradiction documented in today's Xaltha note).
- Actions: added `source/human` (filer of record; re-verified OPEN immediately before the edit). Wave-2 residual comment posted.

### #1395 — deploy-pm-stack (epic #973)

- Strengths: complete label signal; title enumerates the exact component set; blocked_by edges to #1393/#1394 added by the Felix lane today; sequencing gate (goes last, by design) on record.
- Gaps: none residual.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #1777 — Declare rustdesk + rd-picker-autogrant units

- Strengths: title carries its own safety constraint and provenance; declaration work merged (PR #1953 — both units declared, home-manager check covers them).
- Gaps: no source/* (wave-1 lead). No status/* — deliberately not forced (Felix lane documented that no repo status label honestly encodes "waiting on a planned hands-on switch").
- Actions: added `source/human` (human-filed follow-up from code#2775; re-verified OPEN immediately before the edit). Remainder is the gated activation, on record. Wave-2 residual comment posted.

### #1871 — Scheduled Bolt

- Strengths: complete minimum signal for its class (kind/infrastructure, priority/low, effort/xs, source/dispatch).
- Gaps: body is the generic Jules Bolt dispatch prompt with no darwin-nix target or acceptance — a dispatch artifact, not scoped work (three prior triages + both of today's lanes concur). Disposition belongs to the dispatch owner / Drew.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #1883 — Scheduled Suggestions

- Strengths: source/dispatch + work/assigned present from filing; priority/low + kind/chore added earlier today.
- Gaps: no effort/* (wave-1 lead). No AC — not appended: a dispatch tracking record, not scoped work; disposition is the dispatch owner's / Drew's call.
- Actions: added `effort/xs` (sibling dispatch records, e.g. #1871, carry effort/xs; re-verified OPEN immediately before the edit). Wave-2 residual comment posted.

### #1889 — Scheduled Bolt

- Strengths: source/dispatch + work/assigned from filing; priority/low + kind/performance added earlier today (kind/performance fits the Bolt performance-digest class).
- Gaps: no effort/* (wave-1 lead). No AC — dispatch-prompt artifact, not scoped work.
- Actions: added `effort/xs` (sibling consistency with #1871; re-verified OPEN immediately before the edit). Wave-2 residual comment posted.

### #1895 — Scheduled Suggestions

- Strengths: standing dispatch vehicle; its one recorded run is fully resolved (its filings #1896/#1887 both closed, re-verified 2026-11-27).
- Gaps: priority normal → low applied earlier today by the Xaltha seat (verified live this pass). Observation left unchanged: effort/l sits oddly on a vehicle next to effort/xs siblings, but the body is a full dispatch-session prompt, both earlier lanes left it, and no queue task reads it.
- Actions: none by wave 2. Verified complete, no changes. Wave-2 residual comment posted.

### #2013 — main-broken @6af58a6, cai-claude-apim-proxy

- Strengths: title carries commit/target/arch; priority/critical + main-broken consistent; AC in body; effort/s added earlier today.
- Gaps: no source/* — the only missing family. Series state: oldest of three same-target filings (#2013 @6af58a6, #2047 @f196d33, #2082 @243bbb9) sharing the vertexinc source-fetch root cause (404 / SAML SSO) root-caused on #2082; cross-links and Drew's source-delivery decision are on record in today's census notes on all three.
- Actions: added `source/dispatch` (CI-dispatcher filing like its siblings; re-verified OPEN immediately before the edit). Wave-2 residual comment posted restating the series cross-link.

### #2047 — main-broken @f196d33, cai-claude-apim-proxy

- Strengths: complete label signal; the three-option Drew decision (SSO-approved CI fetch path / sanitized-public mirror / remove-or-optionalize the package) is spelled out in today's Xaltha note.
- Gaps: none residual; series cross-links on record.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2082 — main-broken @243bbb9, cai-claude-apim-proxy

- Strengths: root cause diagnosed on this issue itself (2026-11-23 triage); status/blocked set earlier today, replacing needs-triage — the wave-1 series inconsistency is reconciled (all three now status/blocked).
- Gaps: queue/queued still sits beside status/blocked — noted in the wave-2 comment and deliberately left: queue/* mirrors the queue worker's own state and is never hand-edited; the fleet monitor reconciles it.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2234 — main-broken @ca11035, mcpx-agent-restart (flake checks tracker)

- Strengths: complete label signal; live tracker for the flake checks workflow — the watch appends deduped recurrences here (latest signature: deploy-services-tests, flock missing).
- Gaps: wave 1's status conflict already resolved by the Felix lane today (−status/in-progress, kept status/parked; +blocked_by edge to developing-today/code#16312). Cross-link to #2312 (same workflow, mcpx-agent-restart signature) on record in today's notes. A lane posted a fresh agent note at 17:36Z today — actively tended.
- Actions: none (deliberately nothing on a live tracker beyond verification). Verified complete, no changes. Wave-2 residual comment posted.

### #2240 — ci-fix: flake checks build failing on fix/2236-lsof-diagnostic-exit1

- State: CLOSED since enumeration — closed 2026-11-29T15:28Z (Felix lane 0640-AE, verified-closed, after that lane's census pass removed status/parked because its resume condition had fired). The underlying fix had landed via merged PR #2239 and the PR #2231 test shim (per the thread).
- Actions: none — census does not edit or comment on closed issues. Recorded here only.

### #2312 — main-broken @189700f, mcpx-agent-restart

- Strengths: most completely labelled main-broken in the group (includes area/nix); unblock precisely stated (a nix-capable lane bumps the mcpx-src pin past developing-today/code PR #15293 with a nix-computed narHash and re-runs the check); status/parked set by the Felix lane today, matching the re-parked queue task.
- Gaps: queue/queued beside status/parked — noted in the wave-2 comment, deliberately left (queue/* is worker/monitor-owned). Cross-link to #2234 on record in today's notes.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2315 — Ship fleet git-credential to the laptop seat

- Strengths: title states deliverable, destination and provenance (code#16577 follow-up); body carries an explicit "Acceptance:" paragraph (in-substance equivalent — no heading appended); gate precisely stated (a fleet-static release containing `fleet git-credential`; the code PR #16578 is merged).
- Gaps: kind/feature checked against the repo's live label set — the label exists in dezren39/darwin-nix alongside kind/enhancement, so it is this repo's own coinage and was left as filed (the wave-1 taxonomy-mismatch concern does not apply here). status/blocked set by the Felix lane today.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2352 — amd-6: openchamber systemd launcher points at a deleted /tmp target

- Strengths: model bug title; priority/high fits; Part 1 live repair verified and Part 2 landed via PR #2355 (deploy guards) per the thread; status/blocked set by the Felix lane today.
- Gaps: sole remainder is evidence, not metadata: the unit serving after the next rebuild/reboot with no manual intervention.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2353 — laptop-autocommit: conflict-marker guard (hatch-personal#86 laptop half)

- Strengths: complete label signal with two precise area labels; AC in body and partially met (guard landed via developing-today/code PR #16722, per the thread).
- Gaps: remainder (landing through the Nix configuration + confirmation on the hatch-personal sibling) named in today's Felix note; nothing metadata-side missing.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

### #2356 — Antigravity ACP lane stack: durable Nix module

- Strengths: precise, cold-pickup-ready brief; body carries a "## Acceptance" section in substance (no heading appended); labels completed earlier today from zero at enumeration (kind/infrastructure, priority/normal, area/nix, effort/m).
- Gaps: no status/_/work/_ label — deliberately not set by this pass: a Felix lane has the issue claimed with a PR open (agent notes 15:05–15:56Z today), and the working lane owns its state labels.
- Actions: none. Verified complete, no changes. Wave-2 residual comment posted.

## TOTALS (wave 2)

- assigned: 25
- audited: 25 (all live-verified firsthand this pass — body, labels, recent comments; repo label set read live)
- edited: 7 (#672, #1393, #1394, #1777, #1883, #1889, #2013 — one label addition each, each re-verified OPEN immediately before its edit)
- verified_complete: 17 (open issues needing no residual change: #11, #372, #373, #656, #659, #973, #1395, #1871, #1895, #2047, #2082, #2234, #2312, #2315, #2352, #2353, #2356)
- not_edited: 1 — #2240, closed since enumeration (see below); no census comment posted on it, per the census rule for closed issues
- closed_since_enumeration: 1 (#2240, closed 2026-11-29T15:28Z by the Felix lane as verified-closed)
- labels_added_count: 7 (meta/epic ×1, source/human ×3, source/dispatch ×1, effort/xs ×2)
- ac_appended_count: 0 (every open issue either already carries an Acceptance criteria section, carries it in substance — #2315 "Acceptance:" paragraph, #2356 "## Acceptance" section — or is a bot dashboard / dispatch artifact where AC does not apply: #11, #1883, #1889; each case documented in its wave-2 comment)
- blockers_recorded_count: 0 new by wave 2 (every blocker's identity was already recorded on its issue by today's Xaltha/Felix passes — attended sessions for #372/#656, the Mac measurement for #373, the dry-run report for #659, Drew's confirmation for #1394, the Vertex source-delivery decision for #2013/#2047/#2082, the fleet-static release gate for #2315, the scheduled window for #1393; wave 2 restated the #2013-series cross-link in its comment but claims no new blocker record)
- reprioritizations: none by wave 2. (Same-day, by the earlier passes and verified live here: #1895 priority/normal → priority/low, Xaltha seat; #11 priority added at low where none existed, Felix lane. The wave-1 candidate #656 normal → high was considered and deliberately declined by the Felix lane, with its reason on the issue.) No two-band-or-larger moves by anyone.
- needs-Drew items (all already escalated/on record before wave 2; nothing new surfaced by this pass):
  - #372 — attended Datadog MCP OAuth session on amd (after the standing switch lands the mcpx config entry).
  - #373 — 24h free-space re-measurement on the Mac to confirm the disk-growth mitigation held.
  - #656 — attended `just switch` on the Mac (no completed switch since gen 304, 2026-10-19).
  - #1394 — one confirmation on the deploy install mechanism (thread records both a 2026-11-04 ruling and a later packet-defect note; one Drew confirmation settles it).
  - #2013 / #2047 / #2082 — Vertex source-delivery decision: authorize an SSO-approved CI fetch path, provide a sanitized/public mirror + revision, or remove/optionalize the cai-claude-apim-proxy package. (Vertex org access itself is never touched by the fleet.)
  - #1871 / #1883 / #1889 / #1895 — dispatch-artifact disposition: keep as standing dispatch vehicles or treat purely as dispatch records (dispatch owner / Drew).
- stopped_early: n (fleet gh stayed up for the whole pass; all 25 audited, all 24 open issues commented, all 7 residual edits applied and verified)
