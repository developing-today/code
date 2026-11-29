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
    8822,
    f"""{HDR}
- STRENGTHS: Body is a complete tracking record — directive, what shipped 2026-10-19 (nix copy audited, gaps migrated, vendored copy removed, pinned flake input), the living document (`doc/living/mcpx-dedup-canonical-source.md`), and the register entry (F2.2) are all named. Triage-verified repeatedly, most recently today by census lane CEN-C06.
- GAPS: None material for pickup — no implementation work exists on this issue. The one open follow-up in the body (whether Drew wants a submodule at the old mcpx path for local editing) was never answered.
- FIXES I APPLIED: None needed — priority/low was applied by today's census pass before mine; kind/design already present; no blockers named and none exist.
- REMAINS: Drew's call only — park/abandon this tracking home, or answer the submodule follow-up. Nothing for a lane to pick up.""",
)

c(
    8821,
    f"""{HDR}
- STRENGTHS: Complete tracking record: the `opencode-gateway` AI Gateway, its 2026-10-07 creation and verification, the living document, and register entry C4 are all recorded; the narrow grounded-search exception is correctly cross-pointed to #8807.
- GAPS: None material. Tracking epic #8805 is closed; this home stays open by its own stated rule (until Drew parks/abandons it or a successor supersedes it).
- FIXES I APPLIED: None needed — priority/low applied by today's census pass; kind/design already present.
- REMAINS: Nothing lane-actionable. Drew parks/abandons when he chooses.""",
)

c(
    8820,
    f"""{HDR}
- STRENGTHS: Complete record of the shipped credential architecture (scoped tokens minted and live-tested 2026-10-07, 5 on-disk secrets backed up to Bitwarden with sha256 round-trip), living document and register entry C2 named. priority/low + kind/design already correct.
- GAPS: One record gap, noted in the body itself: Drew's 2026-10-07 plugin question (which plugin rejected the cfat key, and what error) was never fully resolved in the record.
- FIXES I APPLIED: None needed — labels already correct on recheck.
- REMAINS: Nothing lane-actionable; the plugin question is a record gap for Drew if he still cares. Tracking home stays open per its own rule.""",
)

c(
    8810,
    f"""{HDR}
- STRENGTHS: The decision is recorded on the issue (2026-11-22 decision:v1): NixOS laptop target, shell-command CLI, existing fleet auth, no new credentials. Scope and acceptance are crisp, and draft PR #12312 carries the SSH one-command docs checkpoint.
- GAPS: The title's premise is stale — "needs Drew's OS / call-method / auth answers" was discharged by the 2026-11-16 fleet-decidable audit and the 2026-11-22 decision. What actually remains is one hands step plus finishing the prototype; that was only visible deep in the thread.
- FIXES I APPLIED: None to labels (priority/normal, kind/feature, status/blocked all accurate). This comment consolidates the real remainder at the top of the thread.
- REMAINS: Drew (or a coordinated laptop session): run the hands:v1 step — the SSH preflight and documented mcpx call from the NixOS laptop, posting both outputs here. Then the prototype + README can be finished and PR #12312 merged.""",
)

c(
    8809,
    f"""{HDR}
- STRENGTHS: The gate is documented per leg with a full access inventory (comment 6947723371), and the 2026-11-22 #12234 sweep narrowed the owner action precisely. The fleet rule (no knowingly-failing servers) is stated in the body.
- GAPS: 122 comments are mostly repeated prerequisite revalidations; the current per-leg state had to be consolidated from several notes (done below).
- FIXES I APPLIED: None to labels (priority/normal, kind/feature, status/blocked all accurate).
- REMAINS: Drew's logins, per leg: GitHub leg was verified working via a standalone MCP handshake (not yet through the daemon); Datadog leg is not owner-blocked and continues independently; the one narrowed owner action is the Atlassian MCP OAuth login on the laptop — complete it or decline it. After each login, the fleet adds that server to the mcpx set and verifies a real call through the daemon.""",
)

c(
    8808,
    f"""{HDR}
- STRENGTHS: The deliverable this issue exists for is complete and on the thread: the 2026-11-17 per-domain classification covers all 40 register domains with current registrar, current DNS host, a recommendation (stay on Porkbun / move DNS to Cloudflare / full transfer), and rationale for each. Ruling of record (2026-11-06) is in the body.
- GAPS: None in the deliverable. The issue stays open only because its final acceptance item is Drew's.
- FIXES I APPLIED: None needed — priority/normal + kind/feature already correct; no blocker labels apply.
- REMAINS: Drew's per-domain picks from the prepared classification (criterion 2). Any transfers/DNS moves he approves become their own follow-through issues.""",
)

c(
    8807,
    f"""{HDR}
- STRENGTHS: The body records Drew's 2026-11-06 narrow AI Gateway exception precisely (transport for Web Search API traffic only), and the bake-off evidence ($0 spent, HTTP 402 web_search_payment_required, $0 balance) is concrete.
- GAPS: The body's framing is stale: the billing gate it calls unanswered was ANSWERED — the pending-questions ledger item was resolved 2026-11-16 and recorded here 2026-11-17: BYOK, using the provider key (see census lane CEN-C06's note today for the full correction trail). The current real blockers are different: (1) the vaulted `cloudflare.api-token-web-search` failed Cloudflare verification with 401 Invalid API Token in the 2026-11-22 inspection; (2) no implementation design artifact or code surface for the plane exists yet in this repo.
- FIXES I APPLIED: None to labels — status/blocked stays accurate, but for the credential reason above, not the answered billing gate. This comment replaces the stale gate framing at the top of the thread.
- REMAINS: Fleet-side, not Drew: repair or re-mint the web-search token in the vault and verify it against Cloudflare, then stand up the grounded search plane strictly inside the 2026-11-06 ruling (Web Search API via AI Gateway as transport only, provider routing policy + search ledger as designed 2026-11-05).""",
)

c(
    8787,
    f"""{HDR}
- STRENGTHS: Exemplary split of done vs remaining: the repo half is merged and was verified on main 2026-11-23 (PR #11285, `nixos/services/signal-audit` included for host `amd` in `nixos/hosts/default.nix`), and the body states the constraints (root + activation, ride a coordinated switch, kill-family syscalls only) up front.
- GAPS: None in the record. The remaining acceptance (rules actually loaded + the signal-attribution drill via `ausearch -k signal-attribution`) is host-side only and cannot be evidenced from the repo.
- FIXES I APPLIED: None needed — priority/normal, kind/infrastructure, status/blocked all accurate.
- REMAINS: A coordinated root session on amd-6 at the next switch: activate, prove the auditd rules loaded, run the attribution drill, post the ausearch output here. Then this closes.""",
)

c(
    8777,
    f"""{HDR}
- STRENGTHS: Incident record is complete and honest: timeline verified on the laptop, no data lost (18/18 resolutions), sender honestly recorded as unidentified after a fleet-wide hunt that cleared every candidate, and the follow-up attribution work was split to #8787.
- GAPS: None in the record. The incident itself is fixed (services restored 2026-11-11, restart hardening applied as live drop-ins, draft persistence landed via PR #8778 + follow-up).
- FIXES I APPLIED: None needed — priority/normal, kind/infrastructure, status/blocked all accurate for the remainder below.
- REMAINS: One blocked host/config step: deploy the systemd user-unit changes declaratively, delete the live drop-ins, daemon-reload, and run the post-switch health checks — needs a host cutover window/authorization on the laptop. Nothing else is outstanding.""",
)

c(
    8625,
    f"""{HDR}
- STRENGTHS: Body is pickup-ready: parent (#8567), design record sections, and three testable acceptance bullets (per-agent identity/ceiling enforced inside the branch queries, provenance on every hit, audit logging). The dependency history is fully documented in the thread.
- GAPS: None blocking. The slice-1 identity/audit work (PR #15903: AGENT_TOKENS-derived identity, structured query audit log) covers part of the acceptance; the mcpx-namespace wiring per the design remains.
- FIXES I APPLIED: None needed — priority/high + kind/design stand; the recorded blocked_by edge to #8623 is closed and no blocked status remains (correctly).
- REMAINS: Nothing — ready for pickup. The dependency block has cleared (#8622 and #8623 both CLOSED, verified 2026-11-27): next step is the mcpx namespace in front of atlas-core run_search per design §§3–4, with the negative ceiling/scope tests named in the acceptance.""",
)

c(
    8605,
    f"""{HDR}
- STRENGTHS: Precise symptom + evidence (the 2026-11-11 #8568 live proof: answer recorded, incident still open, closed by hand), and the fix is merged: PR #11289 — the answer endpoint now closes the `needs-drew:<ledgerId>` incident via `closeOpenIncidentByKey`, with the alerts test suite green (55 pass incl. the #8605 suite, per the 2026-11-27 park note).
- GAPS: No code gaps. The only unproven acceptance item is the live end-to-end proof, which needs a coordinated run against the live aggregator.
- FIXES I APPLIED: None needed — priority/normal, kind/bug, status/parked all accurate.
- REMAINS: The live proof, when a coordinated run is scheduled: raise a test needs-drew question, answer it, and read the incident as closed in /api/alerts.json with no manual write. Then this closes. No Drew decision needed.""",
)

c(
    8585,
    f"""{HDR}
- STRENGTHS: Clean closing-slice definition (label de-mirroring + final reconciliation, with the slice-1 classification as the method), and the fan-in is now machine-readable: native blocked_by edges to #8581 and #8583 were added 2026-11-25.
- GAPS: None. Slices 1 (#8579), 2 (#8580), 4 (#8582), 6 (#8584) are CLOSED; slices 3 (#8581) and 5 (#8583) remain open — that is the whole block.
- FIXES I APPLIED: None needed — priority/normal, kind/infrastructure, status/blocked all accurate; edges verified present.
- REMAINS: Nothing until #8581 and #8583 close; then this slice is a straightforward pickup (de-mirroring writes removal + one reconciliation pass).""",
)

c(
    8581,
    f"""{HDR}
- STRENGTHS: The verb-contract scope is precisely stated, including Drew's ruling from #8575 (no verb refuses on a degraded leg; it degrades, reports its mode, and continues) and the mirror-cache requirement from slice 2.
- GAPS: Progress state was scattered: the exact-task status pilot slice landed 2026-11-23 (PR #13309 merged), and this issue is now a recorded native blocker for #8583 and #8585 — the remaining verb/fallback slices are the open remainder, not the whole contract.
- FIXES I APPLIED: None needed — priority/high + kind/infrastructure stand; status/parked reflects the current hold between slices.
- REMAINS: Nothing — pickup-ready for the next slice: the remaining verb route/degraded-mode declarations and fallback slices per the body, in the tool itself (pkgs/fleet), each verb reporting its operating mode on every call.""",
)

c(
    8575,
    f"""{HDR}
- STRENGTHS: The design is complete and ruled (Drew, 2026-11-11: implement in full): problem statement, the one-door/one-home principle, and the failure-scenario plan requirement are all in the body.
- GAPS: None at the design level. Rollup state (verified 2026-11-27): slices #8579, #8580, #8582, #8584 CLOSED with merged PRs; #8581, #8583, #8585 OPEN, each already carrying a live queue task — no parent-level packet is needed or missing.
- FIXES I APPLIED: None needed — priority/normal + kind/design correct for a design tracker.
- REMAINS: Nothing — this tracker closes when the designated closing slice #8585 lands.""",
)

c(
    8570,
    f"""{HDR}
- STRENGTHS: Strong recon in the body: the "five tools" are already one Bun/TypeScript monorepo deployed as separate processes, tabulated process-by-process, with the design file and sibling phases (#8568, #8569) named.
- GAPS: None structural. Progress is slice-wise and recorded: the in-process projector-reader slice merged 2026-11-27 (PR #16052 — `pickSource()` prefers the store-backed ProjectorReader when `PM_CORE_PROJECTOR_DATABASE_URL` is set, HTTP reader remains fallback).
- FIXES I APPLIED: None needed — priority/normal + kind/feature correct.
- REMAINS: Nothing — pickup continues with the next consolidation slice per the body's phase plan (merge aggregator, quota gatherer, fleet-feed collector and projector into pm-core; dispatch stays separate).""",
)

c(
    8230,
    f"""{HDR}
- STRENGTHS: Tight follow-on spec: the tool's contract is pinned to §7 of the merged design (PR #8225), the comparison invariants are exact (per-span content hashes, per-version content_hash, bit-identical f32 vectors, §6 provenance additions as the only manifest differences), and failure behaviour is specified (names the version and first divergent span, never degrades to a warning).
- GAPS: The status was stale: the issue carried status/blocked on prerequisites #8227 (shard writer) and #8228 (restore importer) — both are now CLOSED (verified via the dependencies API today), so the gate has cleared. It also carried no kind/* label.
- FIXES I APPLIED: Removed status/blocked (both native blocked_by prerequisites are closed — this issue is UNBLOCKED); added kind/feature.
- REMAINS: Nothing — ready for pickup. Implement `cold-roundtrip-verify` per design §7; acceptance is that the (now-landed) shard writer and restore importer test suites both gate on this tool.""",
    remove_labels=["status/blocked"],
    add_labels=["kind/feature"],
)

c(
    8170,
    f"""{HDR}
- STRENGTHS: Exemplary incident record: root causes (lane working in the primary clone; stale worktree squatting main), the preservation-first fix, and the 2026-11-14 recurrence accounting under Drew's ruling are all documented with paths and timestamps.
- GAPS: The prevention half is still not durable. Fresh evidence today (2026-11-29): the builder's-advocate note (04:16 CST) found /home/user/git/code again holding an unmerged UU file with conflict markers, and lane 0640-E's read-only inspection (13:35Z) found the primary clone again occupied as a lane worktree (branch oc-code-08/atlas-5350-slice). The pattern this issue exists to kill has recurred twice since the "fix applied" entry.
- FIXES I APPLIED: None to labels — priority/critical and status/in-progress remain accurate while the recurrence is live.
- REMAINS: Laptop-side prevention, not a repo slice: keep lanes out of the primary clone (worktree discipline + the pm-git-sync clean-main guard doing its job), and clear the current occupation/dirt on amd-6. This stays open until the prevention holds through a recurrence-free interval.""",
)

c(
    7612,
    f"""{HDR}
- STRENGTHS: Well-formed implementation tracker: the #5831 decision record is the named oracle, scope enumerates node/edge types and the v1 operations, and acceptance demands per-invariant tests plus a three-surface parity suite over a shared fixture graph.
- GAPS: Two label/status tangles: status/needs-triage was still carried after 30 comments of triage (stale), and status/blocked names no issue blocker — the actual gate is a programme-timing decision under epic #2056, recorded in the thread. Progress state: slices 1–2 are MERGED (PR #15469, 2026-11-26: id-core graph navigation + wire format); the remaining operations/parity work is the open remainder.
- FIXES I APPLIED: Removed status/needs-triage (plainly stale). Kept status/blocked, with the gate named here precisely: implementation timing is a separate later decision under programme epic #2056 — there is no native blocked_by dependency.
- REMAINS: The remaining v1 slice set (operations beyond slices 1–2 + the CLI/script/agent parity suite) once the #2056 timing decision lands; the decision itself is a programme call, not a lane blocker for preparatory slices.""",
    remove_labels=["status/needs-triage"],
)

c(
    6759,
    f"""{HDR}
- STRENGTHS: Proper umbrella form: the #5925 design is complete in the parent, the end state is enumerated (the exact `fleet init` ensure-set), and slices are checkboxed in the body with per-slice landing notes in the thread (pidstat collector ✓, tree-size family landed, boot-record fold LANDED 2026-11-28 via hatch-personal PR 132, queue task 22899 completed).
- GAPS: One stale gate: the init.sh-deletion slice was recorded as blocked on #5770 (generic restorer) — #5770 is now CLOSED (deployment-epic M3, verified in #5765's 2026-11-27 recheck), so that gate has cleared and the deletion slice is unblocked.
- FIXES I APPLIED: None needed — priority/normal, kind/feature, status/triaged all accurate.
- REMAINS: Nothing blocking: remaining slices per the body checklist, with the ~/tools/init.sh deletion slice now gated only on its own care (it deletes a live seat file — coordinate with the seat keepers when picked up).""",
)

c(
    6651,
    f"""{HDR}
- STRENGTHS: The ruling, background, and three acceptance criteria are crisply recorded, and the thread carries the full delivery trail.
- GAPS: None remaining. The issue was stale-open: census lane CEN-C05 re-verified firsthand today that all three criteria are satisfied, and removed the stale status/blocked + queue/blocked labels — but left closure to the owning lane. I am closing it on that evidence:
  - Criterion 1 (reconstruction recorded): evidence at comment 6728506094.
  - Criterion 2 (Muse-side equivalent live): PR #15709 MERGED 2026-11-26; its blocker #15631 (main NixOS breakage) CLOSED 2026-11-26; the 2026-11-27 verify pass (task 24330) found alignment-handler.service active/running with zero failures.
  - Criterion 3 (one live end-to-end pass): staged pass recorded — Fleet run 45880717721, 11 tests, ACK→RESULT (offline sender, per the standing no-live-send rule).
- FIXES I APPLIED: Closed as completed on the evidence above.
- REMAINS: Nothing.""",
    close=True,
)

c(
    6581,
    f"""{HDR}
- STRENGTHS: This is the single merged record Drew ordered 2026-11-06 ("merge the designs and migrate tables over. now."), reconciling the §9 placement audit (PR #5689) and designs #5690–#5693 into one wave plan; PR #14768's read-only schema artifact inspector is merged.
- GAPS: None structural. Wave state (verified 2026-11-27): #5691 CLOSED; #5690, #5692, #5693 OPEN, each with its own triage and a bounded remainder (PG decommission gate, consumer cutover, archive drop date-gate respectively — see their census notes).
- FIXES I APPLIED: None needed — priority/high + kind/infrastructure stand for Drew's standing migration order; status:in-review reflects the wave's staged state.
- REMAINS: Nothing at the tracker level — work proceeds on the three open wave children; this tracker closes when they do.""",
)

c(
    6513,
    f"""{HDR}
- STRENGTHS: Build order comes straight from the design (#6436 §11), parent (#5678) and object model (#2048) are named, and the thread keeps an accurate slice ledger.
- GAPS: None. Slice state (verified 2026-11-26): slice 1 landed (#8419), slice 2 landed (PR #13631 merged 2026-11-23, #13522 closed), slice 4 closed (#13524). Remaining: slice 3 — databases (#13523, OPEN) and slice 5 — fidelity/re-import (#13525, OPEN). No live queue item covers either — that is the only gap, and it is a routing gap, not a spec gap.
- FIXES I APPLIED: None needed — priority/normal + kind/feature correct.
- REMAINS: Nothing — pickup-ready: implement slice 3 (#13523) next per the design's build order, then slice 5 (#13525); this tracker closes when both land.""",
)

c(
    6381,
    f"""{HDR}
- STRENGTHS: Acceptance criteria are explicit (tag suggestions, NL search, metadata extraction, model integration, configurable settings), and the thread's triage history is thorough.
- GAPS: The stated blockers have cleared — #6377 (decouple Web UI) and #1061 (provider registry) are both CLOSED — and the routed design spike #14478 has also CLOSED (GO for AI-assisted tag suggestions; see census lane CEN-C05's note today for the decision detail). What remains is the owner decision the spike recorded, not engineering discovery.
- FIXES I APPLIED: None needed — priority/low + kind/enhancement stand; status/parked accurately reflects the deliberate park pending that decision.
- REMAINS: Drew: the owner decision recorded at the close of spike #14478 (scope of the AI file-management features beyond tag suggestions). After that call, the tag-suggestion slice is pickup-ready.""",
)

c(
    6312,
    f"""{HDR}
- STRENGTHS: A real plan of record: Drew's 2026-11-05 decision (all seven themes planned), the first implementation items he agreed, and native child issues carrying the work. Progress is measurable and was reported 2026-11-27: 35 child issues, 16 closed (45%); six of the seven v1 design issues closed.
- GAPS: None at the epic level. The first-implementation trail is recorded in the thread (#6276, #10695, #10706, #10708, #10709, spike set #6300/#7913–#7917 with their current states).
- FIXES I APPLIED: None needed — priority/normal + kind/feature correct for the plan-of-record epic.
- REMAINS: Nothing — work proceeds on the child issues; this epic closes when the Phase 14 children do.""",
)

c(
    6276,
    f"""{HDR}
- STRENGTHS: The body is a complete core-topic charter: Drew's Phase 14 principles verbatim, the research/design-only mandate, and a v1 design plus v2–v4 follow-on ladder already recorded in the thread.
- GAPS: The sequencing gate was prose-only: the thread's verdicts name #1067 as the gate (its ownership pick is Drew's outstanding call), but no native blocked_by edge existed, and the issue carried a stale status/needs-triage alongside status/blocked + status/waiting-dependency (the needs-triage label has since been removed in today's census pass).
- FIXES I APPLIED: Added a native blocked_by edge to #1067 (OPEN) so the sequencing gate is machine-readable. Priority/high left standing — the gate is a live Drew decision, and this is the first implementation theme Drew agreed in the Phase 14 plan.
- REMAINS: Drew: the #1067 ownership pick. Once it lands, the ladder recorded here is the pickup route.""",
    add_blocked_by=[1067],
)

c(
    6279,
    f"""{HDR}
- STRENGTHS: Complete Phase 14 core-topic charter (Drew's principles, research/design mandate), with triage confirming the v1 design already delivered (PR #8243).
- GAPS: None structural. Live remainder sits in the v1 slices #10927 and #10930 (both OPEN); their follow-up tasks are terminal, so residual work stays with those slice records, not this umbrella.
- FIXES I APPLIED: None needed — priority/low + kind/feature stand for a long-horizon research umbrella.
- REMAINS: Nothing — this umbrella stays open as the topic tracker while #10927/#10930 carry the remaining slice work.""",
)

c(
    6280,
    f"""{HDR}
- STRENGTHS: Complete core-topic charter; the version ladder state is verified repeatedly in the thread (v1 delivered: #6300, #6302, #6303 CLOSED; #6301 — agents-as-citizens v2 outline — OPEN with its own queue coverage; plan of record #6312 OPEN).
- GAPS: None. The parked status is deliberate and accurately labelled (status/parked + status/triaged).
- FIXES I APPLIED: None needed — priority/normal + kind/feature correct.
- REMAINS: Nothing — pickup continues on child #6301; this tracker follows the Phase 14 plan of record.""",
)

c(
    6228,
    f"""{HDR}
- STRENGTHS: A phased implementation programme with the design note as authority (PR #6223 merged; recommendation GO with phasing), each phase's semantics pinned (Phase 1 = #5375 escaping fix with the §5 `exact` invariant).
- GAPS: None structural. Progress is recorded slice-wise: Phase 3's manifest-derived CLI filter slice is in flight as PR #15995 (opened 2026-11-27, task 26078).
- FIXES I APPLIED: None needed — priority/normal + kind/enhancement stand; status/in-progress is accurate.
- REMAINS: Nothing — pickup continues phase by phase per design §8; the current open slice is PR #15995's review/merge, then the next manifest-derived filter slice.""",
)

with open(os.path.join(W, "decisions.jsonl"), "a") as f:
    for d in D:
        f.write(json.dumps(d) + "\n")
print("wrote", len(D), "decisions")
