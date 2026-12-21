P = "Census 2026-11-29 (Felix):"
ITEMS = {
    3016: {
        "comment": P
        + """ recovery-pass note (CODE-6R). The original census lane applied this issue's label fixes before it was interrupted, but its census comment never landed; recording it here after live verification.

STRENGTHS: complete repro and acceptance (failing mcpx test names + commands in the body); actively triaged.
GAPS: none material for pickup.
FIXES I APPLIED: none needed in this pass — verified live that the earlier fixes are in place: priority raised normal -> high (mcpx is a daily-driver surface) and the stale status/blocked removed; the queue/blocked label stands because the mcpx-tool-bridge #2940 gate is real and still open.
REMAINS: fix the failing mcpx tests once #2940's gate clears; no Drewry decision needed."""
    },
    2295: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete design context (companion to #2294, shared state model); priority/normal, kind/enhancement present.
GAPS: none material.
FIXES I APPLIED: none needed — status/blocked is accurate and the native blocked_by edge to #2294 (open) is in place.
REMAINS: implement after #2294's state model lands; no Drewry decision needed."""
    },
    2294: {
        "remove": ["status/parked", "queue/parked"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete design (four-surface state model, explicit gate condition); thorough triage history.
GAPS: the park was stale — the recorded gate (park until #2062's subscription decision) has already lifted.
FIXES I APPLIED: removed status/parked and queue/parked. Verified firsthand today: #2062 is CLOSED, so the park condition recorded on this thread no longer holds; status/triaged (already present) is now the operative state.
REMAINS: the state-model implementation itself; no Drewry decision needed.""",
    },
    2292: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: exemplary sequencing (steps 0-3 with the spend gate stated up front); complete triage history.
GAPS: none material.
FIXES I APPLIED: none needed — status/blocked + queue/blocked are accurate: step 0 (the spend) is deferred by Drewry's recorded 2026-11-16 decision.
REMAINS: Drewry's call — the step-0 spend stays deferred until he lifts it; step 1 (RTT mesh measurement) has no blocker and can run first when the programme resumes. FOR DREWRY: spend deferral stands until you say otherwise."""
    },
    2263: {
        "remove": ["status/needs-triage"],
        "add": ["status/triaged"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: decisive verdict of record (ADOPT the two-tier split, 2026-11-27) with per-child dispositions and a named next step.
GAPS: one discrepancy a pickup lane must resolve first: the 2026-11-27 triage of record states prerequisite #2260 is CLOSED, while the body gates on a "follow-up A" — confirm follow-up A's identity and state before scoping the get.rs wiring. Also carried a stale status/needs-triage despite repeated triage.
FIXES I APPLIED: removed status/needs-triage, added status/triaged.
REMAINS: the get.rs surface wiring once follow-up A is confirmed; the #2261 Adopt/Drop/Adapt call is Drewry's (tracked there).""",
    },
    2262: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: precise slice history — the held-ranges slice landed today (PR #16661, merged) and the remainder is named exactly.
GAPS: none material.
FIXES I APPLIED: none needed — the native blocked_by edge to #2261 (open) is in place and accurate.
REMAINS: Follow-up B (get.rs wiring) after #2261's Adopt/Drop/Adapt decision, which is Drewry's."""
    },
    2261: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete decision record (PoC landed review-gated via PR #10660; draft PRs #16409/#15735 carry the review surface); criteria 1-2 verified met in-thread.
GAPS: none material for pickup.
FIXES I APPLIED: none needed — priority/normal was added by the parallel census pass today; status labels are accurate.
REMAINS: criterion 3 is Drewry's Adopt / Drop / Adapt call on the swarm substrate — FOR DREWRY. It also gates #2262's remainder."""
    },
    2227: {
        "add": ["status/in-progress"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete implementation record (PRs #14175/#14176 and hatch PRs #17/#18 landed the fleet side); the calendar gate is documented in-thread.
GAPS: carried no status/* label at all despite active work.
FIXES I APPLIED: added status/in-progress (oc-code-04 is actively working the OpenClaw side; a Felix lane stood down today to avoid collision).
REMAINS: the OpenClaw-side landing, then the calendar verification owned by hatch#13 (warn-log review + enforce flip due ~2026-11-30).""",
    },
    2179: {
        "remove": ["status/in-review"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete record — the code fix merged via PR #2212; the remainder is named precisely.
GAPS: carried a stale status/in-review alongside status/blocked (nothing is in review; the remainder is physical).
FIXES I APPLIED: removed status/in-review; status/blocked stands.
REMAINS: FOR DREWRY / hands — the physical inventory step in Osseo (part of the #12234 hands set; siblings #1095/#1097/#1099/#1101). No agent-actionable slice until then.""",
    },
    2177: {
        "remove": ["status/blocked", "queue/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete programme scope with per-child states; the blocker was named precisely, which made this unblock checkable.
GAPS: none material.
FIXES I APPLIED: removed status/blocked and queue/blocked — UNBLOCKED. The recorded gate was #8427 (OpenClaw gateway down since 2026-11-28); verified firsthand today that #8427 is now CLOSED, so the blocked state is stale. No native edge was added: the blocker is closed, an edge would only re-block the graph.
REMAINS: the programme-coordinator remainder (children dispositions are tracked on their own issues); no Drewry decision needed.""",
    },
    2174: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete pilot record with the go/no-go gate stated (48h pilot evidence) and an honest no-go disposition.
GAPS: none material.
FIXES I APPLIED: none needed — status/parked + status/triaged accurately reflect a tracker parked on its pilot gate.
REMAINS: revisit only if the refusal-failover pilot is re-run; the related pilot decision lives on #3150 (Drewry's)."""
    },
    2171: {
        "add": ["kind/infrastructure"],
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete scope (usage/billing hub aggregator->D1 retarget) with acceptance.
GAPS: carried no kind/* label.
FIXES I APPLIED: added kind/infrastructure (hosted-data retarget work). Priority/normal already present and right.
REMAINS: the retarget implementation, sequenced with the Cloudflare-first programme (#14866 family); no Drewry decision needed.""",
    },
    2170: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: precise remainder — everything is landed except the post-switch receive proof.
GAPS: none material.
FIXES I APPLIED: none needed — labels are accurate; the receive proof was stalled by the same OpenClaw gateway outage tracked as #8427, which I verified CLOSED today (see #2177), so the proof can be re-attempted on the next live gateway window.
REMAINS: run the post-switch receive proof; no Drewry decision needed."""
    },
    2155: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: exact scope (durable D1-backed reply-threading index) with the dependency named.
GAPS: none material.
FIXES I APPLIED: none needed — the native blocked_by edge to #9568 (open) is verified in place; priority/normal was added by the parallel census pass today. I did not add a kind/* label: the issue spans design and implementation and no single existing kind label is unambiguous.
REMAINS: implementation after #9568; no Drewry decision needed."""
    },
    2154: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass, concurring with the parallel census note already on this thread.

STRENGTHS: the defect is pinned precisely — the digest's queue join still reads the frozen legacy Turso DB.
GAPS: none material.
FIXES I APPLIED: none needed — priority/high (added by the parallel census pass) is right for a live-data correctness bug.
REMAINS: repoint the digest queue join at the live broker; no Drewry decision needed."""
    },
    2091: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: current state is well recorded — pieces 1-2 landed (#14232 closed, PR #16032 merged 2026-11-27).
GAPS: none material.
FIXES I APPLIED: none needed — labels accurate; piece 3 is unblocked.
REMAINS: piece 3 implementation; no Drewry decision needed."""
    },
    2072: {
        "comment": P
        + """ full re-read (body, labels, all comments, native edges) in the CODE-6 recovery pass.

STRENGTHS: complete tracker with child states maintained in-thread.
GAPS: none material.
FIXES I APPLIED: none needed — status/in-review reflects the tracker's review state; note this issue is also the recorded wake-gate for parked queue work on #15339 (task 23871 wakes when #2072 closes), so its close-out should be deliberate when the last child lands.
REMAINS: close when its remaining children land; no Drewry decision needed."""
    },
}
