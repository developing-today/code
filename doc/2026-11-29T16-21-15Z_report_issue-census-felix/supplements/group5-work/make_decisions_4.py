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
    8408,
    f"""{HDR}
- STRENGTHS: Ownership is cleanly split (this issue owns enforcement; #5203 owns counters/meters/reports — no duplicate dashboard), acceptance is testable (admission/shaping at the actual WAN scheduler, budget-threshold holds, provider hard-wall margins, 95% pause of deferrable jobs), and the dependencies are edge-shaped: native blocked_by edges to #5030 (OPEN) and #5203 (OPEN) verified present; the third named dependency #1084 is CLOSED (satisfied).
- GAPS: An old duplicate-priority flag (priority/normal + priority/low) is resolved on recheck — only priority/low stands. No implementation has started, correctly: both gates are open.
- FIXES I APPLIED: None needed on recheck.
- REMAINS: Two gates: (1) Drew's ratification of the #5030 egress design (PR #8399 merged 2026-11-11; ratification pending — flagged on my census decision list); (2) #5203's authoritative measured metrics. Then implementation is the pickup.""",
)

c(
    8324,
    f"""{HDR}
- STRENGTHS: This is a Scheduled Suggestions dispatch container, and its record is complete: the pass it tracks ran 2026-11-13 (lane code-d, bounded gh-API form) and its only filing, #9602, is CLOSED (completed 2026-11-18). Three re-checks (2026-11-17, 2026-11-24, 2026-11-26/27) concur: no follow-on.
- GAPS: It carried no kind/* label.
- FIXES I APPLIED: Added kind/tracker (it is a tracking container, per the #5648 container precedent). priority/low stands.
- REMAINS: Nothing — the container stays open as its run's tracking record; no new survey or filings belong here.""",
    add_labels=["kind/tracker"],
)

c(
    8282,
    f"""{HDR}
- STRENGTHS: The scope has the right safety shape (template bundles reference programs by identity + content hash, never silently re-hosted binaries; strip rules are explicit and manifest-recorded — member lists, credentials/secrets, per-user data, grants stripped by default; a template never carries another user's identity material), with the design of record cited (#6278, decision D5).
- GAPS: One label anomaly worth the holder's eye: the issue carries `status:in-review` (with a colon) rather than the fleet's usual `status/in-review` spelling — left untouched in this pass rather than guessed at. State note: slice 6 LANDED (PR #15979 merged 2026-11-27, verified by fleet-command run 45961836667 at the exact head); the issue was auto-closed by the PR's closing linkage and correctly REOPENED the same day, because per the PR body slice 6 does not complete this issue.
- FIXES I APPLIED: None needed — priority/normal + kind/enhancement accurate.
- REMAINS: The full durable round-trip (export → import as a working world) and the remaining acceptance, in later slices. Ready for the next slice.""",
)

c(
    7011,
    f"""{HDR}
- STRENGTHS: The question is Drew's and it is empirical by design (find the concurrency sweet spot where the sandbox VM finishes the most work per credit — 95% CPU with 35 completions beats a ground-to-halt box), with a baseline already taken (2026-11-07) and a sampled-profile plan. Execution issue for tracked goal goal_8c75ed164542.
- GAPS: It carried no kind/* label. Venue/gate state is precise: the sweep must run on the sandbox VM itself (4 vCPU — laptop/Actions venues cannot answer it), gated on a quiet window; the last check from the VM (2026-11-28) found the gate NOT met on memory only.
- FIXES I APPLIED: Added kind/research. priority/normal + status/parked stand.
- REMAINS: Nothing but the quiet window: when the sandbox VM is idle enough, run the sampled load sweep at stepped concurrency, record the sweet spot here, and fold it into delegation practice. No Drew decision needed.""",
    add_labels=["kind/research"],
)

c(
    6992,
    f"""{HDR}
- STRENGTHS: The outage report is evidence-grade: both write endpoints (POST /v1/sessions, POST /v1/tasks) answering 502, four consecutive days of failing scheduled runs cited by run ID, and the structural point made plainly — the failure-recovery path dispatches through the same dead service.
- GAPS: None in the record. State update from today's census (CEN-C05, re-verified firsthand): THE OUTAGE IS STILL LIVE — the newest deduped recurrence (2026-11-29T13:09Z, run 46265780075) now fails with HTTP 530 / error 1033, and a further recurrence at 14:49Z today shows the main-broken watcher unable to file its own breakage through pm-dispatch. Down since 2026-11-04.
- FIXES I APPLIED: None needed — priority/high + kind/bug stand (a month-long dead dispatch service whose consumers include breakage-filing itself).
- REMAINS: Restore the pm-dispatch service (the 530/1033 signature points at the tunnel/origin being down, not the app logic), then verify both endpoints answer and the daily upstream sync completes. First step for the picker: check the service's origin/tunnel health before touching code.""",
)

c(
    6972,
    f"""{HDR}
- STRENGTHS: The flag is filed exactly as the mechanism intends: a hypothesis for the controlled-test mechanism (#1342), not an order — with the quantified trade (Beam 1.0 AA II 17.7 → 17.73 on two consecutive pulls, down from 30 at seating; bandmates priced on the same pulls) and an explicit "no config change is proposed by this issue".
- GAPS: None. The wait is edge-shaped: native blocked_by edge to #1342 (OPEN) verified present.
- FIXES I APPLIED: None needed — priority/low, kind/feature, status/triaged + status/waiting-dependency all accurate.
- REMAINS: Pool-composition owns the decision: Beam is currently priced as wall-insurance pending the R31 scout re-lead test. The flag resolves when #1342's mechanism evaluates it — no lane action and no Drew decision needed here.""",
)

c(
    6284,
    f"""{HDR}
- STRENGTHS: This rung's own deliverable is COMPLETE: entry condition met (#6283 CLOSED, v1 design merged via PR #10692), the refined custody & lifecycle outline posted (task 13294, 2026-11-16), and the dependency-ordered next-step breakdown filed (task 21493, 2026-11-23). Its recorded dependency edge (#10695) is CLOSED/satisfied.
- GAPS: None. The rung stays open because its breakdown children are in flight (Q1 #13739 CLOSED; Q2 #13744 OPEN/in progress, with the rest of the child set tracked on the issue) — CEN-C04 concurs today. That is also what gates #6285 (v3) downstream.
- FIXES I APPLIED: None needed — priority/low + kind/feature accurate.
- REMAINS: Nothing at this rung — it closes when its breakdown children land.""",
)

c(
    6282,
    f"""{HDR}
- STRENGTHS: A Phase 14 core topic whose version ladder is now COMPLETE: v1 #6308 CLOSED (2026-11-18), v2 #6309 CLOSED (design via PR #13749), v3 #6310 CLOSED (outline via PR #14469), v4 #6311 CLOSED as completed (creator-ecosystem outline on main via PR #16614, 2026-11-28) — each with its follow-on children filed.
- GAPS: None found on recheck.
- FIXES I APPLIED: None needed — priority/low + kind/feature accurate for a core-topic tracker.
- REMAINS: Nothing at the topic level — the v4 breakdown children (#16615–#16618) carry the forward work; this tracker follows them.""",
)

c(
    6281,
    f"""{HDR}
- STRENGTHS: A Phase 14 core-topic umbrella with real measurements already banked: the first 10x stress run #13087 is CLOSED (PR #15095 merged; recorded result: 256 active-world hub ceiling).
- GAPS: None. Open children carry the remainder: #6304 (v1 design) and #13088 (100x feasibility — itself gated on the #13087 record, now available). The reference-laptop run noted as outstanding on #13087's record is a venue item for that child, not this umbrella.
- FIXES I APPLIED: None needed — priority/low + kind/feature accurate.
- REMAINS: Nothing — the umbrella follows #6304 and #13088.""",
)

c(
    5964,
    f"""{HDR}
- STRENGTHS: Drew's requirement is stated with its trust chain intact (the server compiles user code itself — never trusted pre-compiled; placement + hot-swap on tick boundaries; capability-gated), as V3 of the #5955 programme (statements S36–S38, S45). Its two recorded dependency edges (#5995, #5996) are both CLOSED/satisfied.
- GAPS: None. Implementation is landing in slices, verified on the thread: server compile/capability gate (PR #14243), interface hash/activation checks (PR #15458), compile cache (PR #15478), publish/swap registry (PR #15581), per-user sandbox instances + tick-boundary state restore (PR #15756), slice-6 call path `FunctionHost::call` with trap isolation (PR #15973).
- FIXES I APPLIED: None needed — priority/normal + kind/design accurate.
- REMAINS: Two named follow-ups: crash recovery and budget integration. Then this V3 stage closes, and with it the #5955 programme.""",
)

c(
    5955,
    f"""{HDR}
- STRENGTHS: The programme tracker for Drew's 2026-11-04 worlds mega-brief carries the full decomposition record (113 statements, S1–S113, each mapped to a child or an existing issue), and delivery is nearly complete: 11 of 12 mapped children are CLOSED (#5956, #5957, #5958, #5959, #5960, #5962, #5965, #5966, #5970, #5977, #5987).
- GAPS: None. Sole remaining child: #5964 (dynamic user functions, V3) — open with its crash-recovery + budget-integration remainder, slices landing.
- FIXES I APPLIED: None needed — priority/normal + kind/design accurate.
- REMAINS: Nothing — this tracker closes when #5964 closes.""",
)

c(
    5648,
    f"""{HDR}
- STRENGTHS: The record is unambiguous and repeatedly verified: this issue is a Scheduled Suggestions dispatch container (its body is the dispatch prompt, not a change request), its run outputs #5649 and #5650 are both CLOSED, and six prior triage passes plus today's CEN-C04 pass all reach the same verdict — stale, not a work item, nothing remains to implement.
- GAPS: One genuine ambiguity the passes disagree on, recorded plainly: #8324's container note cites THIS issue as the precedent for containers staying OPEN as tracking records, while CEN-C04's note today recommends closing this one. Both positions are on record; the class rule needs one word from Drew rather than another lane's guess.
- FIXES I APPLIED: None — deliberately: closing a tracking container against a cited precedent is Drew's call, not a census fix. priority/low stands.
- REMAINS: Drew, one line: close stale Scheduled Suggestions containers when their run outputs are closed (this one first), or keep them open as records (the #8324 precedent)? Flagged on my census decision list. Either way, no work item exists here.""",
)

c(
    5536,
    f"""{HDR}
- STRENGTHS: Active implementation umbrella with receipts: phases A–C landed (#3800/#3801/#3802), phase E quote/linked-batch builder (PR #5777), slice-1 gateway wiring (PR #14798 merged, closes #14393), and a fresh code-level scoping against current main (2026-11-26, design doc §3 invariants / §4 phases A–G). The governing rule is stated in the body: if implementation shows design #2063 wrong, file a design amendment rather than diverging silently.
- GAPS: It carried two priority labels (priority/high + priority/normal). Nothing in the record marks this as expedite-class or unblocking work — it is sound feature implementation in progress, the default band, matching its sibling implementation issues from the same filing batch (e.g. #5535 at priority/normal).
- FIXES I APPLIED: Normalized priority to the single band priority/normal (removed priority/high). kind/feature + status/in-progress stand.
- REMAINS: Nothing — ready for the next slice: file and land the slice-2 packet (production binding of the conversion engine + the rate-authorisation flow per design #2063, doc/2026-11-01_design_id2063.md).""",
    set_priority="priority/normal",
)

c(
    4604,
    f"""{HDR}
- STRENGTHS: Standing tracker for the git-hygiene-sweep job (filed to close acceptance box 5 of #1371), verified live at filing and re-verified since: the schedule registry records git-hygiene-sweep ENABLED on its 4-hour cadence (doc/fleet-schedule-registry.md), and each run's reconciliation outcome is recorded where the job's instruction requires.
- GAPS: None. This tracker stays open BY DESIGN — its acceptance is a continuing condition (job enabled + outcomes recorded), not a finish line.
- FIXES I APPLIED: None needed — priority/normal + kind/infrastructure accurate.
- REMAINS: Nothing — the sweep's runs are the ongoing evidence; if the job is ever retired, this tracker closes with it.""",
)

with open(os.path.join(W, "decisions.jsonl"), "a") as f:
    for d in D:
        f.write(json.dumps(d) + "\n")
print("wrote", len(D), "decisions")
