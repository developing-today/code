P = "Census 2026-11-29 (Felix):"
CEN = "concurring with the parallel census note (lane CEN) already on this thread, whose claims I verified against live state in this pass."
ITEMS = {
    1409: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: pool-flag item with the measurement context in-thread (companion to #1672). PRIORITY VALIDATION: carried two bands earlier today (normal + low); verified live it now carries exactly one — priority/normal — correct on the merits: a measured pool-routing change is ordinary sound work, not polish. FIXES I APPLIED: none needed. REMAINS: its scoped measurement slice; no Drewry decision needed."""
    },
    1400: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: umbrella actively landing slices; the native blocked_by edge to #1248 (open) is verified in place; PR #16234 in review. PRIORITY VALIDATION: single band, correct. FIXES I APPLIED: none needed. REMAINS: its remaining slices; no Drewry decision needed."""
    },
    1384: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the framing decision at the top of the body is SETTLED — Drewry adopted the supervisor design on 2026-10-27 (comment 6449925704) — so no decision is outstanding despite the old framing. FIXES I APPLIED: none needed. REMAINS: child #9963 only; no Drewry decision needed."""
    },
    1377: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the deferral is a recorded, accepted-risk decision by Drewry (2026-11-16) with a revisit date (~2027-02-16). PRIORITY VALIDATION: band kept as-is — a deliberately deferred item is not escalated by age (#9199: age alone never escalates). FIXES I APPLIED: none needed — status/blocked accurately reflects the deliberate deferral. REMAINS: the ~2027-02-16 revisit; no action until then."""
    },
    1362: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: remainder is in flight (PR #14175 merged today; PR #16714 pending). GAPS: carries status/in-review + status/blocked together — I left both: a remainder PR is genuinely in review while the rest is gated; neither is plainly wrong. FIXES I APPLIED: none. REMAINS: PR #16714's landing, then the final slice; no Drewry decision needed."""
    },
    1352: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ (program-tending child of #1334, live by design). PRIORITY VALIDATION: single band, correct. FIXES I APPLIED: none needed. REMAINS: continuous tending under #1334; no Drewry decision needed."""
    },
    1342: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the gate is named precisely — the controlled pool tests wait on live-dispatch quota headroom (pool-routing programme). This issue is also the native blocker for #1191's pilot. PRIORITY VALIDATION: single band, correct; as a hard blocker it inherits #1191's pressure but #1191 is normal band, so no escalation. FIXES I APPLIED: none needed. REMAINS: run the controlled tests when dispatch headroom exists; no Drewry decision needed."""
    },
    1340: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: meta-reviewer child of #1334, actively worked; criterion 1 is the current front. FIXES I APPLIED: none needed. REMAINS: its remaining criteria under #1334; no Drewry decision needed."""
    },
    1334: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: epic in accurate shape — 11 of 14 children closed; open children #1340/#1342/#1352 all owned and routed. PRIORITY VALIDATION: priority/high, single, correct — the fleet-orchestration programme is important and time-sensitive by the label definition. FIXES I APPLIED: none needed. REMAINS: the three open children; no Drewry decision needed."""
    },
    1282: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: partial delivery is precisely accounted — slice 1 (PR #5032) and the Project-vs-derived trust-ruling lifecycle (PR #14248) are merged. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: the Kaneo-vs-GitHub disagreement comparison slice, which needs its own sizing/design rather than a blind packet; no Drewry decision needed."""
    },
    1280: {
        "remove": ["priority/medium"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: exemplary diagnosis — measured from the affected host: the Deco BE11000 advertises a ULA prefix and itself as IPv6 default router but has no onward global IPv6 path; global v6 dies at hop 1 while IPv4 is healthy (measurement set: comment 6720277252).
PRIORITY VALIDATION: this issue carried priority/high plus the legacy priority/medium. priority/medium is NOT in the ratified band set (critical/high/normal/low), so I re-judged it on the merits: a live uplink defect that stalls payload transfers and breaks npm/pnpm fetches in Nix builds across the home machines is "important and time-sensitive" — priority/high is the right single band.
FIXES I APPLIED: removed legacy priority/medium; priority/high stands alone.
REMAINS: FOR DREWRY / hands — the fix is on the router/ISP side (Deco IPv6 configuration or ISP path), not in this repo; the diagnosis and resume criteria are complete for whoever picks it up.""",
    },
    1270: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the reconciliation tool is built and verified (~/tools/provider-usage/reconcile.py; fixture tests pass incl. the planted-mismatch case); acceptance criteria 3-4 hold. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: the daily-run/adoption remainder recorded in-thread; no Drewry decision needed."""
    },
    1262: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the implementation location is settled in-thread — the single writer is project-reconcile.sh in dezren39/hatch-personal, run hourly; no owner decision outstanding. FIXES I APPLIED: none needed (a stale queue/queued label was already removed by the fleet monitor on 2026-11-28). REMAINS: extend the reconciler for sub-issue Area/Status inheritance and verify on the 13 known children (#1094-#1106); no Drewry decision needed."""
    },
    1255: {
        "add": ["status/blocked"],
        "edges": [1253],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: three independent triages (2026-11-26/27) agree and the gate is named exactly: the design answers (action safety, audit identity) rest on #1253's identity model.
GAPS: the blocker #1253 (open) was named in text and triage but had NO native blocked_by edge, and the issue carried no status/* label.
PRIORITY VALIDATION: priority/low, single, correct — a speculative design layer, "do when convenient," and a blocked issue keeps its intrinsic band (#9199).
FIXES I APPLIED: added the native blocked_by edge to #1253; added status/blocked.
REMAINS: write the conversational-layer design note once #1253 closes; no Drewry decision needed beyond #1253's own open question.""",
    },
    1253: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: complete design scope (identity propagation per layer, role model, audit identity) with the dependent issues mapped — #1255 now carries a native blocked_by edge to this issue (added in this pass), and #9608 is gated on this design per the programme record.
PRIORITY VALIDATION: priority/normal, single, correct — sound design work at the default band; its dependents are low/normal band, so no inherited escalation.
FIXES I APPLIED: none needed here.
REMAINS: FOR DREWRY — design question 4 on this issue is yours and gates #9608; the rest of the design can proceed around it."""
    },
    1248: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: phase-2 accounting is exact — slices #9999/#10040/#10041/#10042/#10043 all CLOSED. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: sole remainder is #10044 (workbook retirement), parked on its calendar gate — one clean week of the live gatherer (#9999) plus the recorded Excel-retirement checks; no Drewry decision needed."""
    },
    1241: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the tracked defect is fixed and verified — the fork defect (developing-today-forks/opencode#560) is CLOSED and the fleet side was live-verified on 2026-11-16 (36 providers / full model catalog via /api/provider). PRIORITY VALIDATION: priority/low, single, correct — only a gated confirmation remains. FIXES I APPLIED: none needed — status/blocked + queue/blocked accurately reflect the one remaining GUI-capability verification, which is routed and gated in-thread. REMAINS: that single verification; no Drewry decision needed."""
    },
    1234: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: programme epic with the remainder owned by three named residuals — #1187 (dispatch v1.1 verifications), #1191 (routing pilot, blocked on #1342), #12677. PRIORITY VALIDATION: priority/high, single, correct for the fleet's executor programme. FIXES I APPLIED: none needed (dual status/in-review + status/triaged left — the epic is both triaged and under active review; neither is plainly wrong). REMAINS: the three residuals; no Drewry decision needed."""
    },
    1233: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: 5 of 6 children CLOSED (#1130/#1131/#1274/#1298/#1371) — both founding defects are addressed by landed work. PRIORITY VALIDATION: priority/high, single, correct. FIXES I APPLIED: none needed. REMAINS: sole open child #7070 (shift-certifier handoff snapshots), whose root cause is recorded in its own thread and whose closure rides with this epic; no Drewry decision needed."""
    },
    1224: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: substantively delivered — staleness counts live on the /projects coverage panel (PR #3992) with the week-over-week delta (PR #15015, merged). PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: one confirmation only — a weekly snapshot rotation showing the delta live on the panel; no Drewry decision needed."""
    },
    1219: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the mechanism is verified working read-only — the 2026-11-26 dry-run classified all 467 non-Done items as DATE-PROPOSE with the Horizon mapping documented; the blocker is precisely located (the scheduled projection does not apply the DATE-APPLY step). Note: Felix's queue-side claim on the slice-3 task (23769) stands. FIXES I APPLIED: none needed — status/ready + queue/queued are accurate. REMAINS: wire the apply step into the scheduled orchestration run; no Drewry decision needed."""
    },
    1191: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the gate is exact — the A/B/C arms need #1342's arm-forcing surface; the native blocked_by edge to #1342 (open) is verified in place, and the gate was re-verified firsthand on 2026-11-28 (task 16809). PRIORITY VALIDATION: priority/normal, single, correct; a blocked issue keeps its intrinsic band. FIXES I APPLIED: none needed. REMAINS: run the pilot when #1342 lands; an uncontrolled comparison would not satisfy the acceptance, so no substitute slice exists. No Drewry decision needed."""
    },
    1187: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: implementation components are landed (PRs #12678/#12687/#12688 merged; Workhorse default route in claimant.py/launch_one.py). PRIORITY VALIDATION: priority/high, single, correct — the dispatcher is the fleet's workhorse path. FIXES I APPLIED: none needed. REMAINS: three acceptance verifications, not implementation — an end-to-end executor:openchamber run without a Claude lane, Fast/Frontier tier configuration, and recorded escalation evidence; no Drewry decision needed."""
    },
    1184: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: programme epic in accurate shape — original coherence children are closed except six, each with live queue coverage (#1182, #1219, #1224, #1253, #1255 and the rollup children). PRIORITY VALIDATION: priority/normal, single, correct for the parent epic. FIXES I APPLIED: none needed — status/parked reflects the programme's deliberate sequencing. REMAINS: the six open children; the only Drewry-gated one is #1182's implementation go (tracked there)."""
    },
    1182: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: design half DONE — the design of record (doc/2026-11-24_design_pm-public-url.md) is on main via merged PR #14740 (2026-11-25): hostname, Cloudflare Access policy (Drewry's Google SSO), failure modes. Acceptance criterion 1 is satisfied.
PRIORITY VALIDATION: priority/normal, single, correct.
FIXES I APPLIED: none needed.
REMAINS: FOR DREWRY — the implementation half waits on your go, per the issue's own acceptance text; the 2026-11-22 direction recorded here defers new public exposure until then. Nothing else is blocked."""
    },
}
