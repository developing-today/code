#!/usr/bin/env python3
import json, os

W = os.path.dirname(os.path.abspath(__file__))
D = []


def c(n, comment, **kw):
    d = {"n": n, "comment": comment}
    d.update(kw)
    D.append(d)


HDR = "Census 2026-11-29 (Felix):"

c(
    8242,
    f"""{HDR}
- STRENGTHS: Drew's ruling is recorded (Antithesis declined 2026-11-10; "we should just consider ways to do deterministic simulations"), and the evaluation scope is exactly bounded (written comparison + recommendation).
- GAPS: None. The issue was stale-open: census lane CEN-C05 re-verified firsthand today that the stated scope is complete and every implementation slice the recommendation produced has landed — evaluation delivered (task 20104); slice 1 synctest pilot (PR #15062 merged); slice 2 record-and-replay transport seam (PR #15153 merged 2026-11-25); slice 3 opt-in TraceCapture + redaction before persistence (PR #15843 merged 2026-11-27). No further next work is named on the issue.
- FIXES I APPLIED: Closed as completed on the evidence above (C05 flagged it for owner-lane closure; the evidence is airtight).
- REMAINS: Nothing. If a further slice is ever intended, it needs its own filing.""",
    close=True,
)

c(
    8427,
    f"""{HDR}
- STRENGTHS: The problem was precisely diagnosed from #6167 §5 (the heartbeat dies with the gateway, so the watch must live outside OpenClaw), with a bounded scope and a drill requirement.
- GAPS: None. The issue was stale-open: census lane CEN-C05 re-verified firsthand today — the off-box watch is built and live (15-minute probe from outside OpenClaw), the schedule registry matches (PR #12705 merged 2026-11-23), the controlled drill was executed 2026-11-22 21:03–21:11 CST with a full timestamped log on this issue, and the watch has since done its job on a real event (it surfaced the current OpenClaw gateway outage, down since 2026-11-28, in the main chat). The stale status/parked was already removed in today's pass; status/in-review stood.
- FIXES I APPLIED: Closed as completed on the evidence above.
- REMAINS: Nothing — the watch is a standing live mechanism now, not an open work item.""",
    close=True,
)

c(
    8479,
    f"""{HDR}
- STRENGTHS: The finding is verified with counts/classes only (no content reproduced): the shard-set boundary is clean (0 secret-bearing rows across all 29 internal DBs; the secret tier holds exactly its labeled set), and the violation is located precisely — 638 secret-bearing chunks co-resident in the production monolith and a full local replica, standing since 2026-11-11.
- GAPS: None in the record. I concur with CEN-C05's note today (which added the missing priority/high): the remediation cannot start because the remediation DECISION has not been made, and the 2026-11-28 revalidations confirm no purge has been executed (staging gate via #5670 still in flight, re-checked without data access).
- FIXES I APPLIED: None needed after C05's priority fix — priority/high, kind/enhancement, status/in-progress stand.
- REMAINS: Drew's decision, stated plainly: (a) purge the secret-bearing rows from the production monolith and local replicas (destructive), or (b) reclassify the monolith/replicas as secret-tier storage and amend the standing rule ("secret material exists ONLY in the 2 secret DBs"). Until it is recorded, no lane can execute either path. Flagged at the top of my census report's decision list — this is the group's one live secret-boundary exposure.""",
)

c(
    5535,
    f"""{HDR}
- STRENGTHS: Bounded implementation issue (design #2048 governs; scope pkgs/id + tests), with an honest current-state line: documents + note-links landed; the multiplayer wiki layer is incomplete. Drew's Q3 read-authority gate is DECIDED (public-by-default with arbitrary group/user grants).
- GAPS: Two defects fixed here: (1) the issue carried two priority labels (priority/normal + priority/medium); (2) status/blocked was stale — its recorded dependency #3819 (durable multiplayer checkpoints/merges, phase 3) is now CLOSED (completed; verified via the API today — lane 0415-H's acceptance audit closed it 2026-11-29), so the block has cleared.
- FIXES I APPLIED: Removed status/blocked (UNBLOCKED — #3819 closed); normalized priority to the single band priority/normal (removed priority/medium).
- REMAINS: Nothing — ready for pickup: phase 3 multiplayer docs/wiki behaviour per design #2048, on top of the landed documents + note-links and the now-closed #3819 checkpoint/merge foundation.""",
    set_priority="priority/normal",
    remove_labels=["status/blocked"],
)

c(
    7573,
    f"""{HDR}
- STRENGTHS: The staleness contract is specified testably (every read carries its replay watermark; beyond the lag bound the replica refuses with retryable `replica-behind`; read-your-writes/monotonic reads against the client's last acknowledged position; presence only as ephemeral TTL'd unjournaled data).
- GAPS: One gate was prose-only: the body's issue dependency #3805 is CLOSED (satisfied), trigger T2 is an event gate (first production spill, or measured stale/refused reads at the holder — no edge applies, per the 2026-11-25 hygiene pass), but phase 1 (#7572, in flight) is an issue gate with no native edge.
- FIXES I APPLIED: Added a native blocked_by edge to #7572 (OPEN). priority/low + kind/enhancement + status/blocked stand.
- REMAINS: Nothing until T2 fires and #7572 lands; then this phase-2 slice is the pickup, per design #5787 §3.""",
    add_blocked_by=[7572],
)

c(
    7572,
    f"""{HDR}
- STRENGTHS: Delivery is nearly complete with receipts: trigger T1 has fired (#3804, #3805 closed), all five implementation slice PRs are merged (#14749, #14991, #15041 et al.), and acceptance criteria 1–2 pass — three independent lane checks today concur (including Felix lane 0640-I's premise check this morning).
- GAPS: None in the record. Sole remainder: the Q2(b) game-day evidence — failover measurements from a DEPLOYED environment, which cannot be produced from a checkout.
- FIXES I APPLIED: None needed — priority/high, kind/enhancement, status/blocked all accurate for an evidence-gated remainder.
- REMAINS: A deployed-environment game day: run the failover sequence (fence → select → grant at epoch+1 → replay barrier → resume) on a real deployment, record the measurements here, and this closes. Venue item, not a Drew decision.""",
)

c(
    7297,
    f"""{HDR}
- STRENGTHS: Drew's 2026-11-07 branch-disposition ruling is recorded verbatim in substance, the per-repo triage protocol is defined (one triage task per repo pilot queue; per-PR validate → close-with-reason or route to finish/merge), and the code slice is verified SATISFIED (2026-11-24 second pass + 2026-11-26 re-verification: no open PR in developing-today/code references this batch; salvages #8047, #8616, #7940 et al. merged).
- GAPS: It carried no kind/* label despite being a pure cross-repo tracker (with 1,921 comments of batch record). The remaining slices belong to the opencode / openchamber / nix repo batches — outside this repo.
- FIXES I APPLIED: Added kind/tracker. priority/low stands.
- REMAINS: The opencode/openchamber/nix slices close on their own repos' triage; this tracker closes when the last repo slice reports in. Nothing for a code-repo lane.""",
    add_labels=["kind/tracker"],
)

c(
    7079,
    f"""{HDR}
- STRENGTHS: The audit Drew ordered (2026-11-07, after the 766 verification found only 8 of 766 "done" tasks truly done) has a recorded first tranche in the body (5,236 closed issues across 4 repos; 200 sampled at the 766 evidence standard; 183/200 legitimate-linked), and the remainder is well-defined with a durable resume point (lane 1737-F's 2026-11-28 triage).
- GAPS: kind/enhancement was plainly wrong for a closure-audit tracker. (Today's census pass already cleaned the triple status labels + queue pair down to status/in-progress + queue/queued, which matches reality.)
- FIXES I APPLIED: Replaced kind/enhancement with kind/tracker. priority/normal stands.
- REMAINS: Nothing — the audit remainder continues from the recorded resume point; this tracker follows the tranches.""",
    add_labels=["kind/tracker"],
    remove_labels=["kind/enhancement"],
)

c(
    7030,
    f"""{HDR}
- STRENGTHS: The problem is proven, not asserted: the broker claimed lowest-number-first while Drew's label design maps expedite⇒90 / next-up⇒70 (verified against turso_queue.rs on four dates), so Drew's expedite set was systematically deprioritized. The fix chain is landed: brief ratified, label-mapping fix merged (PR #12755, 2026-11-23), live-store re-band recorded (PR #12464), #12744 closed.
- GAPS: None in the record. Two narrow remainders (per CEN-C05's consolidation today): (1) the running broker is still pre-fix, so acceptance item 2's live producer-path readback waits on the broker deploy; (2) the #12228 soak — which completes today, 2026-11-29 ~17:10Z.
- FIXES I APPLIED: None needed — priority/critical stands (Drew's expedite set is the fleet's top priority class by definition); status/in-review accurate while the readback is outstanding.
- REMAINS: Deploy the fixed broker build, run the live readback, and record the #12228 soak result; then this closes. The broker deploy is the same seat-binary-refresh item tracked in my census report.""",
)

c(
    7013,
    f"""{HDR}
- STRENGTHS: The watch design (v1) is recorded at filing, the rationale is concrete (deprecations and stealth refreshes silently rot pool/burn math), and the implementation has landed: PR #15857 merged (verified on main 2026-11-27), with follow-on #14236 owning the landing/reconciliation of one orphaned commit's watch artifacts (commit 3f6e88b18 — not on main, no PR; explicitly no rebuild planned).
- GAPS: It carried no kind/* label despite being a standing watch tracker for a tracked goal.
- FIXES I APPLIED: Added kind/tracker. priority/normal stands.
- REMAINS: Nothing at the tracker level — the weekly watch runs from the landed implementation; #14236 carries the artifact reconciliation.""",
    add_labels=["kind/tracker"],
)

c(
    8465,
    f"""{HDR}
- STRENGTHS: The coverage guard is landed (`guardedMain` in pkgs/mcpx/internal/e2e evaluating the runtime ledger against api.Ops()/cli.Commands() after every full suite run), the five exempted CLI features are named (embeddings, feedback, proxy, scripts, skills), and the burn-down LANDED: PR #11240 merged 2026-11-17 delivered the running-group integration coverage, and the five exemption lines are verified gone from `feature_coverage_exemptions.txt` on current main (2026-11-27).
- GAPS: The recorded close condition "remains gated" in two 2026-11-27 verdicts, but neither verdict names what the gate is on this issue — a picker cannot tell from the thread what final evidence closes it. Recording the gap plainly here: the missing artifact is a final full-suite coverage-ledger run on current main showing zero exemptions for this group, attached to this issue.
- FIXES I APPLIED: None needed — priority/normal + kind/test accurate.
- REMAINS: Run the full mcpx suite once on current main and record the clean ledger verdict here; then this closes. No Drew decision needed.""",
)

c(
    6286,
    f"""{HDR}
- STRENGTHS: Standard Phase 14 outline form (scope, entry condition, deliverable), correctly chained: native blocked_by edge to #6285 (OPEN) verified present.
- GAPS: None. Chain state: #6284 (v2) delivered its outline but remains open with children in flight → #6285 (v3) not started → this v4 outline is not yet due (re-verified 2026-11-28: do not start it).
- FIXES I APPLIED: None needed — priority/low + kind/feature accurate.
- REMAINS: Nothing — this step's turn comes when #6285's design is written.""",
)

c(
    6285,
    f"""{HDR}
- STRENGTHS: Outline scope is concrete (live-world migration between hosts, F12.13 read-replica replication, F12.11 multi-node sessions), chained by a verified native blocked_by edge to #6284 (OPEN).
- GAPS: An old duplicate-priority flag (priority/high + priority/low, flagged 2026-11-25) is resolved on recheck — only priority/low stands, matching its Phase 14 ladder siblings. #6284's outline and breakdown are delivered but #6284 remains open with children in flight, so this rung has not started (CEN-C04 concurs today).
- FIXES I APPLIED: None needed on recheck.
- REMAINS: Nothing — resume when #6284 closes with its design recorded.""",
)

c(
    6024,
    f"""{HDR}
- STRENGTHS: The research deliverable exists and is honest about its limits: an answered-provisional three-zone posture is on record, and the counsel-question packet (PR #7804) is merged — expressly without ratifying the posture. Family links (#5977, #5979, #5984, #5986) and the parent (#6018) are all named.
- GAPS: None in the research. Children #6053–#6056 are CLOSED; the decision child #6052 is OPEN and parked (its own gate recorded there).
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/triaged all accurate.
- REMAINS: Drew: ratify (or amend) the three-zone ingestion posture — the decision is routed through #6052. On ratification, the external-corpus gates downstream (#6025's scope exclusions) settle.""",
)

c(
    6018,
    f"""{HDR}
- STRENGTHS: Canonical programme tracker with an auditable statement inventory (S1–S40 with per-statement dispositions) and children closed into it as they complete. Child census (2026-11-27, re-verified today): CLOSED — #6019, #6020, #6022, #6023, #6026, #6027, #6028 (7 of 11).
- GAPS: None at the tracker level. Open children carry the remainder, each with its own gate: #6021 (boundary remediation wave — see #8479's Drew decision), #6024 (licensing gate — decision routed via #6052), #6025 (first-pass corpus — blocked on #3125), #6029 (embed provenance audit — repair filing gated on #3125).
- FIXES I APPLIED: None needed — priority/normal + kind/tracker accurate.
- REMAINS: Nothing — the tracker closes when its four open children do.""",
)

c(
    5678,
    f"""{HDR}
- STRENGTHS: A design-to-make-designs programme that actually delivered: the competitor feature matrix is merged (PR #7887), and all cluster/importer design children are closed (#5837–#5848, #6439 — including AI-over-notes and Joplin), verified 2026-11-27.
- GAPS: None. The remaining downstream implementation lives outside this programme, principally #6513 (Notion importer, OPEN — slices landing).
- FIXES I APPLIED: None needed — priority/normal + kind/design accurate.
- REMAINS: Nothing — this programme tracker follows #6513 and any further follow-on designs it spawned.""",
)

c(
    4919,
    f"""{HDR}
- STRENGTHS: A measured adoption problem, not a vibe: the mechanism landed with #1582 (completion records support pool/model/effort/cost_usd), and the meta-reviewer measured 1 of 846 post-landing completions carrying any telemetry keys (task 6525, mostly nulls), with model_hint non-null in 0 of 5,743 payloads.
- GAPS: The code chain was independently re-verified complete (lane 1437-G stand-down, 2026-11-27: no authorable slice remains) — what is missing is adoption evidence: completions across worker paths actually carrying the fields at scale, which the #1340 meta-reviewer measures.
- FIXES I APPLIED: None needed — priority/normal + kind/infrastructure accurate.
- REMAINS: Operational rollout: worker completion paths (queue complete callers, lane runbooks) must pass pool/model/effort/cost on every completion; the meta-reviewer's next windows are the verification. This closes when adoption is measured, not when code lands.""",
)

c(
    4904,
    f"""{HDR}
- STRENGTHS: The blocker is documented with everything a human needs: tenancy signup stuck "in progress" for drewrypope@gmail.com, support refs CPCOE-29381 (internal) and follow-ups 261024-000583 / 261026-001280, the "on" cloud account name as given, and the constraints (signup in Drew's own browser; no virtual/prepaid cards; no VPN/proxy). Always Free terms are re-verified in the body.
- GAPS: None in the record — nothing here is automatable until sign-in works (explicitly independent of #5203, per that issue's decision note).
- FIXES I APPLIED: None needed — priority/low + kind/infrastructure + status/blocked accurate.
- REMAINS: Drew (hands): finish the parked OCI signup's final step in your browser on the laptop and note the tenancy name here — or work the Oracle support chat citing both follow-up refs. Then the Always Free provisioning in the body is fleet work.""",
)

c(
    4825,
    f"""{HDR}
- STRENGTHS: Fully specified slice: the four v1 anomaly classes (burn-without-progress, single-session dominance, unattributed growth, + completeness rules) with thresholds as named constants with tests per the design note (`doc/spend-rollups-design-1259.md`), surfacing through the EXISTING alert throat (pm-stack/aggregator/src/alerts.ts, #3676) into Needs-you — no new notification path. A verification leg already landed (PR #16533 merged 2026-11-28: cost-anomaly presentation test suite).
- GAPS: The dependency is real but not edge-shaped: the body says "Depends on the rollup-store slice of #1259" — #1259 is the design issue; its rollup-store implementation slice is the actual gate, so no native blocked_by edge to #1259 itself would be truthful. Recorded here so no picker mistakes the design issue for the blocker.
- FIXES I APPLIED: None needed — priority/normal, kind/feature, task/triage all accurate.
- REMAINS: Land the #1259 rollup-store slice; then this slice is pickup-ready as specified (parent epic #1184).""",
)

c(7574 - 0, f"") if False else c(
    6299,
    f"""{HDR}
- STRENGTHS: Standard Phase 14 outline form (conformance suite as a public kit, capability-provider SDK F13.7, registry listing for shells), correctly chained: native blocked_by edge to #6298 (OPEN) verified present.
- GAPS: None. The ladder state: #6297 (v2) delivered its outline and stands in-review as the slice container; #6298 (v3) is parked on it; this v4 waits on #6298.
- FIXES I APPLIED: None needed — priority/low, kind/feature, status/blocked + status/waiting-dependency all accurate.
- REMAINS: Nothing — this step's turn comes when #6298's design is written.""",
)

c(
    6298,
    f"""{HDR}
- STRENGTHS: Outline scope is evocative and bounded (the ESP32 wing as an id shell: join a world, show a screen, send input — a physical terminal on the same contract), chained by a native blocked_by edge to #6297 (OPEN; edge added by the 2026-11-25 hygiene pass).
- GAPS: A duplicate priority pair (priority/high + priority/low, flagged 2026-11-25) was resolved in today's census pass — priority/low stands, matching the ladder.
- FIXES I APPLIED: None needed after today's fix — status/parked accurately reflects the wait on #6297's child ladder.
- REMAINS: Nothing — resume when #6297's v2 child ladder completes and this v3 outline comes due.""",
)

c(
    6297,
    f"""{HDR}
- STRENGTHS: The v2 outline is DELIVERED (decision record on the issue), its entry condition holds (v1 #6296 CLOSED, design PR #8243 merged), and the issue now correctly stands as status/in-review — the open container for its child slices, which continue independently (the temporary queue/claimed label was properly removed 2026-11-26 when no direct queue task remained).
- GAPS: None found on recheck.
- FIXES I APPLIED: None needed — priority/low + kind/feature + status/in-review all accurate.
- REMAINS: Nothing — this container closes when its child slices land; #6298 (v3) is gated on that ladder.""",
)

c(
    6067,
    f"""{HDR}
- STRENGTHS: Physical ticket with the fleet config-home duty stated (edge router config stored in the same home the switch tickets establish), related fabric work linked (#1084), and correct native blocked_by edges to #6073, #6074, #6075 (all OPEN) added by the 2026-11-25 hygiene pass.
- GAPS: A sequencing contradiction elsewhere in the set, flagged on #6073 (not here): the #6066 epic order puts switches before edge routing (this ticket's own body agrees — "after the Dell switches are racked and configured"), while #6073's hands marker claims the reverse. The edges on THIS issue match the epic and its body, so they stand; the marker on #6073 is the outlier Drew should confirm.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/blocked all accurate; edges verified present.
- REMAINS: Drew, on-site, after the switches: rewire the edge, reconfigure routing, verify WAN/LAN + DHCP/DNS, store the config. Sequencing confirmation requested on #6073.""",
)

c(
    6066,
    f"""{HDR}
- STRENGTHS: The build-out epic carries Drew's story and a proposed sequence (racking → switches → edge routing + mesh → interconnect → cluster), with children owning the work: CLOSED #6076, #6078; OPEN in sequence — #6070, #6071, #6073, #6074, #6075, #6067, #6068, #6077 (all physical, Drew on-site), plus prerequisite power work #1105 and cluster bootstrap #1086 open beyond the ticket set.
- GAPS: One contradiction inside the set, flagged on #6073: its hands marker reverses the epic's switches→routing order. Drew's one-line confirmation is requested there; the epic's order is the plan of record until he says otherwise.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/triaged accurate for a tracking epic.
- REMAINS: Drew's on-site passes, in the epic's sequence; the epic closes when the cluster is up on the stable network.""",
)

c(
    6052,
    f"""{HDR}
- STRENGTHS: The decision content is READY: the three-zone posture is fully reasoned from the GitHub ToS §D analysis (own repos clear; external repos Drew participated in = private personal search, no redistribution; external public bulk = private personal search only, factual metadata always safe), with the research source and the parent gate (#6024) linked.
- GAPS: None in the analysis. The decision is parked: two verify passes record it parked on #6066, and a native blocked_by edge to #6066 (OPEN) was added 2026-11-25 so the wait is machine-readable.
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/waiting-dependency all accurate.
- REMAINS: Drew: make the call on the three-zone posture when the sequence reaches it (the #6066 park is the recorded sequencing). This is the decision child that settles the #6024 licensing gate.""",
)

c(
    6029,
    f"""{HDR}
- STRENGTHS: The requested audit is COMPLETE (task 10396) and should not be rerun — the corpus (107,639 chunks) was measured against the #3125 provenance standard (`repo@hash:path` or source-system marks), and the repair buckets A–E are the defined remainder.
- GAPS: None. The repair filing is gated: buckets A–E are filed and routed only after #3125 (provenance registry phase 1) closes; the native blocked_by edge to #3125 (OPEN) is in place.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/blocked all accurate.
- REMAINS: Nothing until #3125 closes; then file/route repair buckets A–E from the completed audit. Parent programme: #6018.""",
)

c(
    6025,
    f"""{HDR}
- STRENGTHS: The ingestion scope is enumerated exactly (the full repo estate delta-safely, all findable docs including the #5981 sweep's untracked material, and dezren39/cairn), and the readiness ledger is maintained: all other gates are CLOSED (#6019, #6021, #6028, #5981, #6023, #10412), with #6024's scope exclusion (external-repo comments stay out) correctly applied.
- GAPS: None. Sole blocker: the #3125 provenance/occurrence gate (OPEN) — slices 6–7 merged, but slice 8 (end-to-end serve-path verification) is not closed out; its proof PR #14545 is OPEN and mergeable but not merged. Native blocked_by edge to #3125 verified present.
- FIXES I APPLIED: None needed — priority/normal, kind/enhancement, status/blocked all accurate.
- REMAINS: Merge/close out PR #14545 + #3125 slice 8; then the first-pass ingestion is the pickup. Parent programme: #6018.""",
)

c(
    5685,
    f"""{HDR}
- STRENGTHS: Programme umbrella with a completed decomposition: six of seven children are CLOSED (#5891, #5892, #5894, #5895, #5896, #5897), each carrying part of the shared load/measurement machinery the design argues for.
- GAPS: None. Sole remainder: child #5893 (CI tiering), itself blocked on the first stored server-baseline run (see its census note).
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/triaged all accurate.
- REMAINS: Nothing — this umbrella closes when #5893 closes.""",
)

c(
    5007,
    f"""{HDR}
- STRENGTHS: Phase scope is well-formed (backlog state derived from Supabase + GitHub; markdown becomes a generated view; consumers keep the same shape during transition; flip only after the derived view matches), and phase 1 (#5005) is CLOSED.
- GAPS: Its ordering gate was prose-only: the thread names phase 2 (#1744, OPEN) as "the ordering dependency this phase follows", and its sibling phases (#5006, #5008) both carry native edges to #1744 — this one didn't. (status/waiting-dependency was added in today's census pass, matching the siblings.)
- FIXES I APPLIED: Added a native blocked_by edge to #1744. priority/normal + kind/enhancement stand.
- REMAINS: The P0/P1 migration-plan preconditions plus #1744's shared-table migration; then the derived-backlog build + live-stack demonstration + reversible flip per the acceptance.""",
    add_blocked_by=[1744],
)

c(
    5006,
    f"""{HDR}
- STRENGTHS: Phase scope is careful (snapshots land as DB rows first, served JSON derived, shape unchanged, file pipeline kept until the DB path is verified — no big-bang), and the gate was narrowed firsthand 2026-11-28: Move-1 venue #6815 is CLOSED, leaving #1744 as the gate; the native blocked_by edge to #1744 (OPEN) is in place.
- GAPS: None. The migration-plan preconditions P0 (pmp_links backup legs) and P1 (target schema vetted against pm-stack/SHARED-SCHEMA-MAP.md) are named in the body.
- FIXES I APPLIED: None needed — priority/normal, kind/enhancement, status/blocked + status/waiting-dependency all accurate.
- REMAINS: Nothing until #1744 lands and P0/P1 are confirmed; then the DB-first flip is the pickup. Phase 5 (#5008) and phase 4 (#5007) share the #1744 gate.""",
)

c(
    4989,
    f"""{HDR}
- STRENGTHS: All preparatory work is verified done and the write window is fully specified: the project is byte-identical to the post-repair tree (PR #2730), dns_config.yaml holds 151 records, and the plan posture is clean and re-verified read-only 2026-11-26 (exit 0; 0 to add, 0 to change, 1 to destroy — the phantom state entry this issue exists to clear; terraform.tfstate.enc sha256 unchanged, Jan-2025 serial-84 snapshot).
- GAPS: None. The split from #1860 was done precisely so the read-only issue could close while this write window waits for its own authorization (#1860: "NO apply without Drew's explicit go-ahead").
- FIXES I APPLIED: None needed — priority/normal, kind/infrastructure, status/blocked all accurate.
- REMAINS: Drew's explicit go-ahead for the DNS apply window: clear the phantom state entry, re-save the encrypted state, and decide the 9 unmanaged developing-today.com records. Flagged on my census decision list.""",
)

c(
    4986,
    f"""{HDR}
- STRENGTHS: The framework artifact is fully specified (the four placement-record fields — option, rule, pool_read_at with the ≤60-minute measurement gate, supervision — and the closed option set), so placements become re-auditable rather than vibes.
- GAPS: It carried no kind/* label. Acceptance state needs one correction to today's earlier census summary: acceptance item 4 (the weekly audit sample) has LANDED — published as a dated record via PR #16629 (merged 2026-11-29T02:11Z, lane 1952-C). Remaining: item (a) — the placement record emitted on the queue-worker handoff path (PoC PR #10915 reviewed and accepted for rollout) and the OpenChamber dispatcher path.
- FIXES I APPLIED: Added kind/infrastructure. priority/normal stands.
- REMAINS: Roll the placement record out to the two remaining emission paths (queue-worker handoff, OpenChamber dispatcher); then all four acceptance items are met.""",
    add_labels=["kind/infrastructure"],
)

c(
    4921,
    f"""{HDR}
- STRENGTHS: The failure mode is documented with a correction ledger (two windows, 6 corrections, each traced to a single unreliable read — fabricated, truncated, or carried over from a prior run's probe file), so the fix's acceptance is measurable: zero single-read recordings.
- GAPS: None in the specification. State has been unchanged since 2026-11-26 — the two-agreeing-reads gate simply hasn't been implemented in the steward's recording path yet.
- FIXES I APPLIED: None needed — priority/normal + kind/infrastructure accurate.
- REMAINS: Nothing — ready for pickup: implement the two-agreeing-on-disk-reads requirement before any queue-health figure is recorded in the pool-change ledger (hidden_files/pool-change-ledger.md machinery), keeping the append-only correction path for anything that still slips through.""",
)

with open(os.path.join(W, "decisions.jsonl"), "a") as f:
    for d in D:
        f.write(json.dumps(d) + "\n")
print("wrote", len(D), "decisions")
