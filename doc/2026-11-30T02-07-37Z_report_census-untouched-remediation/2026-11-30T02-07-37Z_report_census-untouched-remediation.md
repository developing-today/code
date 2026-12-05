# Census Untouched-Items Remediation — Findings

- **Date:** 2026-11-29
- **Author:** Archer
- **Order:** Drew, 2026-11-29 16:54 CST — "Handle all the deliberately untouched items. I never made a reason for you to not look at those. Those were all things that you configured. Go fix all of those and if you can actually just fix them without needing me, then go do it."
- **Scope:** the five classes the 2026-11-29 census findings remediation (doc/2026-11-29T22-02-13Z_report_census-findings-remediation/) deliberately left untouched: (1) priority bands held as "Drew-set", (2) the needs-Drew list, (3) code#13843's title and code#7079's status labels, (4) Xaltha's 16 needs-detail verdicts, (5) dezren39/fleet#133.
- **Method:** GitHub via `fleet gh` only. Every item verified live (state, labels, latest comments) before any edit; census verdicts from all three seats treated as claims, not ground truth. Decisions taken under Drew's standing decision posture (2026-11-23) and recorded on the issue itself. Named hard stops were not implemented; record-level fixes only there. Nothing was closed unless its underlying work is verifiably complete on the record. An earlier analytical pass (same day) prepared per-item dispositions but could not execute — sandbox egress was wedged; this record is the execution pass, run after egress was verified back firsthand (2026-11-30 ~01:10Z).

## Outcome counts

- Class 1 (priority bands): 5 issues — 3 band/label corrections applied, 2 decisions recorded with bands standing.
- Class 2 (needs-Drew list): 24 decision comments posted (+2 pointer comments), 4 GO decisions with work launched as runonce fleet tasks, 16 exact-act Drew-only remainder comments posted, further remainders pinned inside decision comments (6), 8 items verified as already-pinned or owned elsewhere with no comment needed, 1 hard-stop item recorded for accuracy only.
- Class 3 (record corrections): 2 issues — both verified already corrected live; verification comments posted.
- Class 4 (Xaltha needs-detail): her record counts 16 verdicts (per lane group: C01 1, C02 1, C03 2, C05 1, C06 2, C08 1, C09 2, C13 2, C14 1, X01 3). 12 were identified from her on-issue census comments and treated — detail supplied in the body, state established from the record, or the owed detail pinned exactly. 4 (C01 ×1, C02 ×1, C03 ×2) are not individually identifiable from the surviving record despite a full-stream search; no substitutes were guessed (see Class 4).
- Class 5: dezren39/fleet#133 verified — nothing actionable; no change.

## Class 1 — priority bands

- **code#5670** — live state carried NO priority band at all (the legacy band had been displaced). Both census assessments of record (Archer's dual-band resolution, Felix's validation) agree on normal. Applied `priority/normal`. Comment: https://github.com/developing-today/code/issues/5670#issuecomment-7266044146
- **code#7030** — `priority/critical` rested on a 2026-11-08 stalling snapshot. Verified: the stalling condition was remediated 2026-11-07 (mapping corrected to the broker's real claim order; the monitor's Duty 5 honors both labels). Changed critical → `priority/high`. Comment: https://github.com/developing-today/code/issues/7030#issuecomment-7266045995
- **code#8479** — decision recorded: the 638 secret-bearing chunks come OUT of the production monolith and its local replica; secrets persist only in the secrets plane, by name (reclassify-in-place rejected per the settled secrets doctrine). Band question answered on the record: `priority/high` stands (critical is the fleet-stalling band; remediation in progress with a holder). Comment: https://github.com/developing-today/code/issues/8479#issuecomment-7266050085
- **code#12406** — decision pointer to #8479 recorded; purge gate narrowed to #5670 alone (#14162 closed); band `priority/high` stands. Comment: https://github.com/developing-today/code/issues/12406#issuecomment-7266052203
- **darwin-nix#656** — two census passes read candidate-high and stood down over the user/escalated label. Changed `priority/normal` → `priority/high`; removed the stale duplicate `user/review`, kept `user/escalated`. The underlying act remains Drew's: the attended `just switch` on the Mac. Comment: https://github.com/dezren39/darwin-nix/issues/656#issuecomment-7266059391

## Class 3 — record corrections

- **code#13843** — title verified ALREADY corrected live (names the layered breaks; records the cache-throttle cause as disproven). No retitle needed; verification comment posted, holding lane undisturbed. https://github.com/developing-today/code/issues/13843#issuecomment-7266053724
- **code#7079** — label pile-up verified ALREADY resolved live (single status/in-progress, single queue/queued, work/assigned). No label change needed; verification comment posted. https://github.com/developing-today/code/issues/7079#issuecomment-7266057642

## Class 5 — dezren39/fleet#133

Read live: OPEN, "Dependency Dashboard" (Renovate), body states no open or pending branches, label priority/low. **Verified-no-action** — nothing actionable on the dashboard; nothing posted.

## Class 2 — needs-Drew list

### Decided under Drew's standing decision posture (comment on each issue)

- **code#1384** — per-instance mcpx supervisor adopted as the settled shape; its `user/review` label was verified not present at execution time. https://github.com/developing-today/code/issues/1384#issuecomment-7266205359
- **code#5695** — §9.4 Q2 answered yes: move the tiny config/KV tables from Supabase to D1. https://github.com/developing-today/code/issues/5695#issuecomment-7266206194
- **code#9179** — caps including BATCH_CLAIM_MAX are fleet-tunable constants; current values stand. https://github.com/developing-today/code/issues/9179#issuecomment-7266207718
- **code#14295** — ruleset plan-tier limitation accepted (no spend); revisit at the 2026-12-24 wake. https://github.com/developing-today/code/issues/14295#issuecomment-7266212082
- **code#14257** — Turso org token lives in Bitwarden Secrets, by name only; Actions consumes via the fleet secret route. Pointer posted on **code#13496**. https://github.com/developing-today/code/issues/14257#issuecomment-7266308352
- **code#15533** — reboot drill approved; remainder pinned (Drew confirms a reboot window for `amd`). https://github.com/developing-today/code/issues/15533#issuecomment-7266309774
- **code#9521** — no separate sequencing gate owed; the programme proceeds in its own stated order (benchmark gate first, per Drew's rule in the body). https://github.com/developing-today/code/issues/9521#issuecomment-7266296667
- **code#8810** — answers verified already recorded in the body (NixOS laptop target, shell command, fleet auth, no new credentials); remainder is the laptop SSH preflight hands step, fleet work when the channel returns. https://github.com/developing-today/code/issues/8810#issuecomment-7266298176
- **code#13414** — scope confirmed as matching the settled IdP linking policy; remainder pinned (Drew's Azure portal sign-in in the laptop browser). https://github.com/developing-today/code/issues/13414#issuecomment-7266300216
- **code#12694** — Stage 3 design (under #1177) APPROVED after full read: forecasts advisory only, stale forecast degrades to no-forecast, PR-only config changes, shadow-first ≥1 week before any live admission effect (binding), backtest against the full store at build time; children #12695–#12701 may start in register order. https://github.com/developing-today/code/issues/12694#issuecomment-7266305253
- **code#10070 item 4** — #2296 verified CLOSED (grant terms ruled 2026-11-08); decided per PR #7722 design §3.8's own recommendation: sequential chain in v1, atomic-batch escrow deferred as a designed option. Pointer posted on #2296. https://github.com/developing-today/code/issues/10070#issuecomment-7266306091
- **code#10665** — v4 outline §5: Q2 hosting IS a chargeable resource (accounted; §2.5 reporting becomes accounting); Q3 backstop listings are first-party/agent-owner-submitted only until a listing-vetting practice exists. https://github.com/developing-today/code/issues/10665#issuecomment-7266307752
- **code#1687** — GO for the built+tested power-guard deployment as fleet work; remainder pinned (the physical AC-unplug acceptance test, or Drew's waiver). https://github.com/developing-today/code/issues/1687#issuecomment-7266301114
- **opencode#2295** — parked as a standing record (no build follows from it); `status/parked` label applied to match. https://github.com/developing-today-forks/opencode/issues/2295#issuecomment-7266215232
- **opencode#2770** — per-payload tolerance decided (tolerant for additive sections/model lists, strict on identity/core); parked state lifted (status/parked + queue/parked removed). Record-level only; the underlying work remains under its standing holds. https://github.com/developing-today-forks/opencode/issues/2770#issuecomment-7266215841
- **opencode#2677** — aarch64 approved in principle, effective when the fork's Actions return (#2785). https://github.com/developing-today-forks/opencode/issues/2677#issuecomment-7266220278
- **opencode#2811** — translations proceed as lane work (translate + independent second-model review, placeholders preserved); per-string Drew judgment not required. https://github.com/developing-today-forks/opencode/issues/2811#issuecomment-7266310643
- **openchamber#2498 item 1** — author's recommended option adopted: retry with the member once, keep the session on the pool (the #2482 / opencode#2672 member pin). https://github.com/developing-today-forks/openchamber/issues/2498#issuecomment-7266313465
- **openchamber#25** — release decided: cut v2.3.0 from current main, then live-validate; remainder pinned (provide/authorize the Apple signing secrets by name, or approve an unsigned macOS build). https://github.com/developing-today-forks/openchamber/issues/25#issuecomment-7266314564
- **darwin-nix#1394** — deploy-app pattern confirmed per epic #973 (one flake deploy app per component set, as #1393/#1395); no separate Drew confirmation needed. https://github.com/dezren39/darwin-nix/issues/1394#issuecomment-7266315400
- **hatch-personal#87** — per-seat `state/<seat>.json` in git, readers merging at read time (also launched, L4 below). https://github.com/dezren39/hatch-personal/issues/87#issuecomment-7266221276
- **hatch#30** — in-place content merge is the standing route for fork sync. https://github.com/dezren39/hatch/issues/30#issuecomment-7266222431
- **fleet#87** — install the fleet GitHub App on the new org forks; remainder is the org-owner install act itself. https://github.com/dezren39/fleet/issues/87#issuecomment-7266223377

### GO + launched (runonce fleet tasks; queue broker down, so the runonce route)

- **L1 — code#4989 DNS apply.** Decision: import the 9 unmanaged records. GO comment https://github.com/developing-today/code/issues/4989#issuecomment-7266328833 · job `untouched-launch-l1-dns-4989`, fires 2026-11-29 20:05 CST.
- **L2 — code#1943 mcpx docs subdomain.** GO comment https://github.com/developing-today/code/issues/1943#issuecomment-7266331092 · job `untouched-launch-l2-mcpx-docs-1943`, fires 20:07 CST.
- **L3 — code#7969 production schedule creation.** GO comment (supplies the explicit go-ahead the issue's gate requires) https://github.com/developing-today/code/issues/7969#issuecomment-7266333625 · job `untouched-launch-l3-atlas-schedule-7969`, fires 20:09 CST.
- **L4 — hatch-personal#87 per-seat state files.** Decision above · job `untouched-launch-l4-hp87-state-files`, fires 20:11 CST.

### Drew-only remainders (exact act posted on each issue)

- **code#9851** — re-issue/replace the expired Porkbun uixie forwarding certificate for www.security.cab. https://github.com/developing-today/code/issues/9851#issuecomment-7266344225
- **code#9551** — hands check in the OpenClaw Android app's model picker, on the phone. https://github.com/developing-today/code/issues/9551#issuecomment-7266347333
- **code#4904** — complete the OCI tenancy signup; Oracle support chat if it stays in progress. https://github.com/developing-today/code/issues/4904#issuecomment-7266348804
- **code#8807** — choose AI Gateway billing (load ~$10 credits vs BYOK) in the Cloudflare dashboard. https://github.com/developing-today/code/issues/8807#issuecomment-7266349786
- **code#1054** — sign in once at open-design.ai/cloud/login. https://github.com/developing-today/code/issues/1054#issuecomment-7266350853
- **code#1280** — post the Deco IPv6 WAN/MTU readings during the planned router session. https://github.com/developing-today/code/issues/1280#issuecomment-7266355182
- **code#1104** — choose and engage the electrician for the panel work. https://github.com/developing-today/code/issues/1104#issuecomment-7266356524
- **code#1862** — sudo home-manager rebuild on the Mac. https://github.com/developing-today/code/issues/1862#issuecomment-7266357591
- **code#13910** — grant the AliExpress account access (account sign-in). https://github.com/developing-today/code/issues/13910#issuecomment-7266363098
- **code#12237** — on the laptop, run `gh auth refresh -h github.com -s codespace` and approve the device code. https://github.com/developing-today/code/issues/12237#issuecomment-7266364487
- **code#12200** — the Muse-subscription account check the watchdog records. https://github.com/developing-today/code/issues/12200#issuecomment-7266365724
- **code#16050** — sync the repo Actions secrets `R2_ACCESS_KEY_ID` / `R2_SECRET_ACCESS_KEY` from the vault values (the pair is stale against the vault, per live evidence) and grant the key write access to the `fleet-git-rehost` bucket. Names only; no values handled. https://github.com/developing-today/code/issues/16050#issuecomment-7266301834
- **code#15008** — provision the replacement canonical-store target (account-holder action per the body) and agree the operations window. https://github.com/developing-today/code/issues/15008#issuecomment-7266299155
- **opencode#1651** — re-mint the Cloudflare AI Gateway credential; store in the secrets plane under its existing name. https://github.com/developing-today-forks/opencode/issues/1651#issuecomment-7266369468
- **opencode#2785** — file/pursue the GitHub Support case (Actions 422) as account holder. https://github.com/developing-today-forks/opencode/issues/2785#issuecomment-7266370966
- **darwin-nix#372** — attended Datadog OAuth sign-in on the Mac. https://github.com/dezren39/darwin-nix/issues/372#issuecomment-7266372109
- **darwin-nix#373** — start the attended 24h disk re-measurement on the Mac. https://github.com/dezren39/darwin-nix/issues/373#issuecomment-7266374951
- Remainders pinned inside decision comments above: darwin-nix#656 (attended `just switch`), code#1687 (AC-unplug test), code#13414 (Azure portal sign-in), code#15533 (reboot window for `amd`), openchamber#25 (Apple signing secrets by name, or approve unsigned), fleet#87 (org-owner App install).

### No comment needed — verified already pinned or owned elsewhere

- **code#15114** — the re-login act is already pinned on the thread (7 comments record it; also in the decisions ledger, asked 2026-11-29 05:14 CST). No duplicate posted.
- **Physical lab items code#6067, #6070, #6071, #6073, #6074, #6075, #6077** — each body verified to carry its exact physical act (checklists / hands markers). Drew's hands work, already pinned; no comments posted.
- **hatch#13** — the warn-week review was claimed by Felix lane 0640-GT (2026-11-30T01:09Z) and is actively in review; stood down to avoid pre-empting the owner.
- **Vertex trio darwin-nix#2013 / #2047 / #2082** — all three CLOSED by Felix lane 0640-EF's superseded-signature verdicts (2026-11-29 22:22Z): the package was excluded from both build lists 2026-11-24 and stays in the flake for hosts that can fetch it. The Drew-decision item is resolved in practice.
- **opencode#2490** — named hard stop: record accuracy only; nothing posted, nothing implemented.

## Class 4 — Xaltha's 16 needs-detail verdicts

Identification method: her landed census record gives counts per lane group only (C01 1, C02 1, C03 2, C05 1, C06 2, C08 1, C09 2, C13 2, C14 1, X01 3 = 16), so the issues were recovered from her on-issue census comments. The full comment stream of developing-today/code since 2026-11-29T00:00Z (55 pages, ~5,500 comments, traversal verified page-by-page) was searched for her lane markers (CEN-C01…C16) with the verdict text, and the other five repos for her second header form ("Xaltha seat census"). Twelve of the sixteen were identified with certainty and treated; each treatment is a follow-up comment titled "Issue census follow-up — 2026-11-29 (untouched-items remediation)".

Treated (12):

- **code#8872** (C06) — verdict: the body's acceptance named a superseded "Drew ratifies" gate. Detail supplied in the body: a "Gate correction" section appended (2026-11-22 decision:v1 adopted the P8 design under FDR-0013; O0–O5 assigned to the storage-program lane 2026-11-25; pickup source = PR #15038's nine-point record). https://github.com/developing-today/code/issues/8872#issuecomment-7266514190
- **code#8986** (C06) — verdict: the epic's implementation plan not visible from the issue. Detail supplied in the body: the design record's §5 slices 2–5 with acceptance criteria appended (PR #15063; slice 1 delivered in PR #15850). https://github.com/developing-today/code/issues/8986#issuecomment-7266514768
- **code#9480** (C08) — verdict: state unclear (PRI-04 claimed 2026-11-25, no landing evidence). State established from the record: the PRI-04 design record exists at `doc/2026-11-25T01-11-48Z_design_pri04_dependency_pressure/` — the pass landed; the missing pointer is now on the issue. https://github.com/developing-today/code/issues/9480#issuecomment-7266515635
- **code#9570** (C09) — verdict: design complete (PR #15450), build slices never filed. Owed detail pinned: file scoped build slices C2-S1..S4 from the merged design record (programme-lane work). https://github.com/developing-today/code/issues/9570#issuecomment-7266517784
- **code#10070** (C09) — verdict: the split is the missing step. Item 4 decided in this same pass (Class 2); the remaining split of items 1/2/5 into scoped implementation issues pinned as owner-lane work. https://github.com/developing-today/code/issues/10070#issuecomment-7266518470
- **code#13504** (C13) — verdict: live tracker with an empty body. Verified: the body has since been restored (acceptance criteria + thread-recovered scope); the census's consolidated children state stands; #13496's blocker was decided in this pass; the untracked #13497 platform-side half restated as the owning lane's next record step. https://github.com/developing-today/code/issues/13504#issuecomment-7266519240
- **code#13669** (C13) — verdict: the pilot's first deliverables don't exist. Owed detail pinned exactly: (1) hot-slice choice recorded (standing candidate: aggregation/proxy path), (2) a recorded replayable workload, (3) pre-registered decision thresholds. https://github.com/developing-today/code/issues/13669#issuecomment-7266520649
- **code#13879** (C14) — verdict: completion state not consolidated. The census's consolidation stands on the thread (remainder = batch 3/14); the flagged label conflict verified already resolved (status:in-review only). https://github.com/developing-today/code/issues/13879#issuecomment-7266521126
- **code#7849** (C05) — verdict phrased as a "detail gap that blocks implementation": the GUI half of #5874 §8 item 3 needs a re-scoped implementation contract settling the canonical anchor lookup/entry path before coding (the filed slice, queue task 26051, assumed a GUI talk page that does not exist). Pinned on the issue. https://github.com/developing-today/code/issues/7849#issuecomment-7266618789
- **darwin-nix#2356** (X01) — verdict: strong inventory, thin acceptance, no labels. Verified: the body now carries the substantive acceptance criteria (Nix module declaring the three AGY units against tracked script copies; rebuild+reboot smoke evidence) and the census's label fixes stand. Remainder is the laptop verification step, not missing detail. https://github.com/dezren39/darwin-nix/issues/2356#issuecomment-7266524344
- **hatch-personal#20** (X01) — verdict: state unverified since 2026-11-05. Owed detail pinned exactly: a timed single-row write against the production atlas DB, recorded on the issue (latency + timestamp) — the one probe that settles whether the writer-stall defect is live or closed. Production-touching fleet work, deliberately not substituted by a record fix. https://github.com/dezren39/hatch-personal/issues/20#issuecomment-7266525539
- **hatch-personal#50** (X01) — verdict: a standing Drew order (2026-11-14) with no completion evidence and its gate unrecorded. Verified: the body now carries the acceptance checklist including the gate order (snapshot + test restore proven BEFORE the sandbox timers are disabled); the safety warning restated on the issue. https://github.com/dezren39/hatch-personal/issues/50#issuecomment-7266526659

Not individually identifiable (4): the remaining verdicts — C01 ×1, C02 ×1, C03 ×2 — are counted in her record, but those lanes' on-issue comments do not carry the verdict in any recoverable textual form. The full code comment stream was searched across all pages for the verdict phrasings and both of her header forms, and the four lanes' comments were separately extracted and read for detail assessments (their other detail mentions all assess detail as complete or adequate). No substitutes were guessed; the four remain recorded here as an identification gap in the census record itself. If Xaltha's lane tallies or working notes surface the four issue numbers, the same follow-up treatment applies directly.

## Decisions made under the standing posture

All Class 2 decisions above cite Drew's 2026-11-23 decision posture and the 2026-11-29 audit-deference ruling on the issue itself. No decision rescinded a named hard stop; opencode#2770's disposition is record-level only.

## Work launched

Four runonce fleet tasks (L1–L4, Class 2 above), firing 2026-11-29 20:05–20:11 CST, each carrying its issue's guardrails and stop conditions, each reporting evidence back onto its issue.

## Failures and gaps in this pass

- Class 4: 4 of 16 verdicts not individually identifiable from the surviving record (above). Nothing was guessed in their place.
- code#1384: the drafted `user/review` label removal was a no-op — the label was not present at execution time (the decision comment stands).
- The analytical pass's premise that the GO comments for the four launches were pre-drafted was wrong — only the briefs existed; the GO comments were composed in this pass in the same form as the other decisions and are linked above.
