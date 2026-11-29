# Issue Census — Findings

- **Date:** 2026-11-29
- **Author:** Archer
- **Scope:** every open issue in developing-today/code, developing-today-forks/opencode, developing-today-forks/openchamber, dezren39/darwin-nix, dezren39/hatch-personal, dezren39/fleet, dezren39/hatch — enumerated first (906 issues), then audited one by one.
- **Method:** GitHub access via `fleet gh` only. Two waves of census workers (wave 1 was largely stopped by a fleet-wide `fleet gh` outage; wave 2 ran staggered and finished every group), plus parallel census passes run the same day by other seats (CEN-* lanes, Felix, Xaltha). Where an issue already carried a same-day census note, the census re-verified live state and applied only residual fixes rather than duplicating verdicts. Per Drew's 2026-11-29 08:00 CST scope correction there were **no edit exclusions**: held, user/owned, user/*-labelled, live-claimed, and named hard-stop issues all received the full census treatment (the census fixes issue metadata/documentation; it never implements issues). Nothing was closed, no closing keywords were used anywhere, and nothing was merged.

## Totals per repo

| Repo                               | Enumerated | Audited                              | Edited  | Verified complete | Closed since enumeration | Not edited (reason)                      |
| ---------------------------------- | ---------- | ------------------------------------ | ------- | ----------------- | ------------------------ | ---------------------------------------- |
| developing-today/code              | 799        | 800 assignments¹                     | 568     | 216               | 16                       | 0                                        |
| developing-today-forks/opencode    | 23         | 23                                   | 1²      | 16                | 1                        | 0                                        |
| developing-today-forks/openchamber | 15         | 15                                   | 11      | 4                 | 0                        | 0                                        |
| dezren39/darwin-nix                | 25         | 25                                   | 7²      | 17                | 1                        | 0                                        |
| dezren39/hatch-personal            | 25         | 25                                   | 24      | 1                 | 0                        | 0                                        |
| dezren39/fleet                     | 10         | 10                                   | 9       | 0                 | 0                        | 1 (#133, Renovate dashboard — see below) |
| dezren39/hatch                     | 9          | 9                                    | 1       | 8                 | 0                        | 0                                        |
| **Total**                          | **906**    | **907 assignments covering all 906** | **621** | **262**           | **18**                   | **1**                                    |

¹ The group files as executed assigned 800 code issues against 799 enumerated — a one-issue boundary overlap in the group files; the duplicated assignment was audited twice and no enumerated issue was missed. (Two group files also corrected their own counts on live execution: code-10032-10974 enumerates 62 issues, not 63; code-09460-09990 enumerates 62, not 60.)
² For opencode and darwin-nix, most label fixes were applied by the same day's parallel census lanes and verified live by the census's own wave-2 pass; the "Edited" column counts only edits made by the census's own workers. Every opencode and darwin-nix issue was independently re-verified live (state, body, labels, comments) before its record was written. Wave 1's six audited opencode issues (#374, #1651, #1677, #1680, #1708, #1876) have their planned fixes recorded in the group record; #1651's blocker is a Drew item (below).

The single not-edited issue: **dezren39/fleet#133**, the Renovate Dependency Dashboard — a bot-maintained tracker Renovate rewrites itself; acceptance criteria and taxonomy labels genuinely do not fit. It was audited, left unlabelled deliberately, and the reasoning was posted in its census comment.

The 18 issues closed since enumeration (by their owning lanes' normal work, never by the census) were verified closed and recorded, not edited: code #6290, #6651, #8242, #8427, #10266, #10416, #10671, #12677, #12986, #13245, #13258, #13623, #16806, #16808, #16809, #16811; opencode #2948; darwin-nix #2240.

## Fix counts by kind

- **Labels added: ~907** by the census's own workers (797 in code, 50 in hatch-personal, 29 in fleet, 22 in openchamber, 7 in darwin-nix, 1 in hatch, 1 in opencode), plus the same-day parallel lanes' fixes that wave 2 verified. **~72 labels removed**, almost all conflict cleanups (dual priority bands, dual statuses, non-taxonomy labels).
- **Label sets created:** dezren39/fleet had **no** priority/_, status/_, effort/* families at all — 19 taxonomy labels were created there before its issues could be stamped. dezren39/hatch-personal was missing most families — 9 labels coined per the taxonomy (kind/bug, kind/docs, priority/high, priority/low, status/blocked, status/in-progress, status/parked, effort/m, effort/l). One label coined in code: `area/typescript`.
- **Acceptance criteria appended: 339** (306 code, 24 hatch-personal, 8 fleet, 1 hatch), always with the original body preserved verbatim above the new section. Where acceptance substance already existed under another heading (`## Acceptance and negative cases`, Deliverables, Proof bar, Wanted/Scope), it was recorded as present, not duplicated.
- **Blockers recorded: 231** (218 code, 7 openchamber, 4 hatch-personal, 2 fleet) — as `## Blockers` body sections, census-comment records, or native blocked-by edges.
- **Census comments:** one `Issue census — 2026-11-29` comment per open issue (verdict, gaps, strengths, exact actions), plus short wave-2 residual notes where a parallel lane's note already stood.
- **Reprioritizations:** see below.

## Reprioritizations

### Two bands or larger (listed individually, per the census brief)

1. **developing-today/code#6285 — priority/high → priority/low.** Applied by a parallel census pass; verified live twice by wave 2 and recorded on the issue. Reason: the issue carried both bands; its siblings #6284/#6286 are low, and the low stamp was the later deliberate state (2026-11-25 bulk pass).
2. **developing-today/code#12228 — priority/critical → priority/normal.** Made by a prior census lane today and documented on the issue's thread; wave 2 verified it and left it as-is.
3. **developing-today/code#9494 — priority/very-high → priority/normal.** A legacy non-taxonomy band normalized to a taxonomy band by a parallel lane; flagged here because the move spans two steps. (Its sibling #9491 went very-high → high.)

### One-band moves and conflict resolutions (summary)

One-band moves include: hatch-personal #50 and #87 (normal → high); code #16207 (low → normal); code #14433 (priority/medium → normal, non-taxonomy cleanup); openchamber #2760 (normal → high, by the Felix pass, concurred — live Linear OAuth tokens, matching its sibling batch); darwin-nix #1895 (normal → low); code #12236 (high → normal); the ruleset-verification series #12291–#12365 (normal → low); and a Felix priority-validation pass in the code-10032 group (several high → normal, low → normal). On top of these, roughly 25 dual-priority or dual-status conflicts were resolved to a single band (e.g. #9460's contradictory status/needs-triage + status/blocked; #9461, #9471, #9485, #9488, #9490, #9505 dual priorities; #13879/#13919/#13984/#14084 duals; #15342/#15344 dual statuses). Every other priority label checked matched its issue's real urgency and was left alone; issues with no priority label received an initial set (recorded as an initial set, not a move).

## Most common gap patterns

1. **Missing `## Acceptance criteria` heading** — the dominant gap by far: 339 issues needed one appended, and one whole group (code-08575-09100, 62 issues) had zero. The acceptance _substance_ was often present under other headings; the heading itself was missing.
2. **Missing lifecycle/effort labels** — status/* and effort/* absent on large clusters: design-register "shipped — tracking home" issues, the ruleset-verification series (#12291–#12365 lacked kind/status/effort and often priority), and epics carrying only app/* + epic labels.
3. **Conflicting or non-taxonomy labels** — dual priority bands, dual statuses (needs-triage beside blocked), and labels outside the taxonomy: `priority/medium`, `priority/very-high`, colon forms `status:in-review` / `status:to-do`, and the bare GitHub-default `enhancement` duplicating kind/* (19 removed in one group alone).
4. **Blockers real but unrecorded** — waits stated only in prose, or nowhere: 231 blockers were recorded during the census. A few issues carry a blocked _state_ with no named blocker anywhere (#1810, #2841, #3016) — flagged in their census comments for their owning lanes rather than filled in by guess.
5. **Repos outside the taxonomy entirely** — dezren39/fleet had no priority/status/effort families (19 labels created); dezren39/hatch and dezren39/hatch-personal had only partial sets. Fleet's issues were effectively untriaged: #128 was completely unlabelled, #88 lacked kind/ci.
6. **Missing priority/\* entirely** on scattered issues (e.g. #9462, #9464, #12677, and 17 issues in the code-09460 group) — initial sets applied.
7. **Thin or empty bodies** — rare but real: code#13504 ("PM platform on Cloudflare: what is left") has a completely empty body; its scope exists only in the title. Acceptance criteria were appended and the gap flagged for the owning lane.

## Notable strengths

- **Issue bodies are generally strong**: unambiguous asks, evidence, repro detail, and epic linkage — e.g. the code-08575-09100 design-register cluster and the pm-stack family, whose blockers are recorded as native blocked-by edges and whose acceptance substance is complete under its own heading.
- **262 issues (29%) were verified complete with no changes needed** — the census comment on each records that verification.
- **dezren39/fleet#128** was the best-specified issue in its repo (full acceptance criteria already present) — it simply had no labels at all; now triaged.
- **dezren39/hatch-personal#1** is an exemplary issue: no changes needed.
- Several issues flagged by the enumeration snapshot as defective had already been repaired by lanes before the census reached them — the live re-verification step kept the census from "fixing" what was already right.

## Needs Drew personally

### developing-today/code

- **#9851** — Porkbun SSL re-issue for www.security.cab (HTTPS broken since 2026-11-01; registrar-side action only Drew can take).
- **#9551** — hands check in the OpenClaw Android app model picker, outstanding since 2026-11-22.
- **#9521** — Nix content-store programme waits on Drew's sequencing decision.
- **#8807** — AI Gateway billing decision: load ~$10 credits vs BYOK vs hold.
- **#8810** — one-command local agent CLI needs Drew's OS / call-method / auth answers.
- **#4904** — OCI tenancy signup stuck "in progress"; only Drew's own browser sign-in + support chat moves it.
- **#4989** — DNS apply window needs Drew's explicit go-ahead, plus his import-vs-document call on the 9 unmanaged developing-today.com records.
- **#5695** — gated on Drew's §9.4 Q2 answer (whether 54 KV/config rows justify D1 as a third data platform).
- **#6067, #6070, #6071, #6073** — physical home-lab build-out tasks in Drew's hands (#6071 deferred by Drew 2026-11-05).
- **#6074, #6075, #6077** — physical lab work on Drew (already user/escalated).
- **#1384** — one-line design decision: adopt the per-instance mcpx supervisor design or keep investing in the takeover handoff.
- **#1054** — one laptop-browser sign-in at open-design.ai/cloud/login (~2 min) is the sole unblock for Open Design quota instrumentation.
- **#1280** — during his planned router session, post the Deco app's IPv6 WAN/MTU details on the issue.
- **#1104** — electrician is chosen with Drew (vendor relationship/payment are his).
- **#1943** — mcpx subdomain: only Drew's "apply it" triggers the DNS change.
- **#1862** — $TMPDIR file-loss: hands rebuild action pending.
- **#1687** — power-guard acceptance test (user/escalated).
- **#9179** — code-constant caps (incl. BATCH_CLAIM_MAX) explicitly need Drew's ruling.
- **#14295** — GitHub plan-tier decision: upgrade the org/plan so rulesets work on the private repo, or accept the limitation as the documented exception.
- **#14257** — blocked on Drew's answer to the question on #13496: the Turso organisation token's placement for Actions.
- **#15008** — account-holder/operations items: provision the replacement canonical-store target and agree an operations window for the live cutover.
- **#13414** — Microsoft federated SSO login: a decision that is genuinely Drew's is outstanding (user/escalated).
- **#13910** — Lab AliExpress inventory waits on Drew for AliExpress account access (the only access grant only he can give).
- **#12237** — hands-only step: add the codespace scope to the fleet's gh login (`gh auth refresh -s codespace`).
- **#12200** — Muse-subscription account check (user/escalated watchdog item).
- **#12694** — the gate is Drew's Stage 3 design review.
- **#15114** — re-login to dev.meta.ai on the laptop; the Meta quota producer stays dark until then.
- **#16050** — R2 write grant for the fleet-git-rehost bucket (unblocks #15539 and the backup alerts).
- **#15533** — scheduled amd reboot window for the live boot drill (code already landed).
- **#7030** — its priority/critical rests on a 2026-11-08 stalling snapshot, not re-verified: confirm or drop the band.
- **#8479** — remediation decision on secret-bearing rows gates the work.
- **#7969** — production schedule gated on Drew's explicit go-ahead.
- **#10070** (item 4) — pending-unit trading via chained option contracts is gated on Drew's confirmation of the escrow/atomic-batch question on #2296.
- **#10665** — Drew's answers to the v4 outline §5 Q2/Q3.

### developing-today-forks/opencode

- **#1651** — Cloudflare AI Gateway credential repair is an account-holder action (blocks Clef classifications).
- **#2785** — GitHub Support case for the Actions-disabled 422; account-holder only, gates fork CI fleet-wide.
- **#2295** — park/abandon/supersede call on the tracking home.
- **#2770** — cli-rs tolerance-policy decision.
- **#2677** — aarch64 Actions-enablement decision.
- **#2811** — human language-review pipeline (task 24232).
- **#2490** — deployment remainder incl. credential binding, owned by code#5060.

### developing-today-forks/openchamber

- **#25** — release version choice, go-ahead to publish, and unsigned-local-build-on-his-Mac vs Apple signing secrets.
- **#2498** — product decision (item 1): whether "Try the next pool model" should retry with the member once and keep the session on the pool, or keep current behaviour.

### dezren39/darwin-nix

- **#372** — attended Datadog OAuth.
- **#373** — 24h Mac disk re-measurement (attended).
- **#656** — attended `just switch` on the Mac.
- **#1394** — one confirmation on the deploy install mechanism.
- **#2013 / #2047 / #2082** — Vertex source-delivery decision (SSO-approved CI fetch path / sanitized mirror / remove-or-optionalize the package).

### dezren39/hatch-personal

- **#87** — one decision blocks the fix: per-seat state files (state/<seat>.json) vs moving the shared state out of git.

### dezren39/hatch

- **#13** — content-throttle enforce-flip decision at the warn-week review, due ~2026-11-30.
- **#30** — platform-level answer on the standing-file guard.

### dezren39/fleet

- **#87** — App-install decision for the ~100 new org forks (already tracked on developing-today/code#6645; not urgent — forks stay current via the central push).

## Process findings

- **Wave 1 collapsed the `fleet gh` path.** Nineteen groups fanning out at once saturated the token cache daemon (127.0.0.1:4802); calls died on GraphQL context deadlines and almost no wave-1 edits landed. Wave 2 ran staggered at low concurrency and completed every group. Census-scale fan-out must be staggered — recorded here so the next one starts that way.
- **Parallel census efforts overlapped.** Other seats (CEN-* lanes, Felix, Xaltha) ran their own census passes the same day over much of the same ground. The census's wave 2 treated their notes as claims to verify, not ground truth — which mattered: two CEN-C16 notes recorded label actions on #16207 and #16797 that were **not actually live**; wave 2 applied them for real. Conversely, most parallel-lane fixes verified cleanly and were not duplicated.
- **Duplicate comments:** worker restarts during one group's apply phase duplicated the census comment on code #24 and #176 and understated actions on #1055's comment; a short correction comment was posted on each of the three, and every edit was verified to have been applied exactly once. The #10054 comment whose wave-1 post timed out with unknown outcome was checked first in wave 2 — it had never landed, and exactly one comment was posted.
- **No GitHub rate-limit (403/429) responses were observed at any point** — every failure was the local cache-daemon/transport layer, absorbed by retry with backoff in wave 2.

## Record

- Master list: `master-list.json` in this folder (enumeration of all 906 open issues with titles, labels, timestamps).
- Group records: `group-*.md` in this folder — per-issue gaps, strengths, actions, and totals for all 19 groups, including wave-2 sections where a group needed a second pass.
- Local copy: `~/workspace/issue-census-2026-11-29/` (FINDINGS.md, master-list.json, records/).
