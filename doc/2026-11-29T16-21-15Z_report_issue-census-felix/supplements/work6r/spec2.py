P = "Census 2026-11-29 (Felix):"
DUAL = """FIXES I APPLIED: this issue carried TWO priority bands (priority/normal + priority/low) after today's bulk prioritization sweep labelled over the original triage band. Resolved on the evidence: the original per-issue triage band (low) stands — it was set deliberately at filing for this mcpx design-series item, and the same rule the sweep lane itself applied to its collisions (defer to the per-issue judgment) applies here. Removed priority/normal; exactly one band (priority/low) remains."""
ITEMS = {
    1950: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: precise state record — the server side landed via PRs #2711/#8512/#12869; the client OAuth half is deferred by a recorded 2026-11-27 decision; #1926 is closed.
PRIORITY VALIDATION: priority/normal verified present (added by today's prioritization sweep) and CORRECT under the label doctrine — ordinary sound feature work, the default band. Exactly one band.
FIXES I APPLIED: none needed.
REMAINS: the deferred client OAuth half, on its recorded schedule; no Drewry decision needed."""
    },
    1943: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: complete DNS change record with the apply step isolated.
PRIORITY VALIDATION: priority/normal verified present (today's sweep) and correct — ordinary default band, one band only.
FIXES I APPLIED: none needed.
REMAINS: FOR DREWRY (hands) — the DNS apply itself; per your #1860 rule your 'apply it' comment is the go-ahead, and it is recorded on this thread. Nothing else is blocked."""
    },
    1931: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: complete tracker child of #1891 with current triage. PRIORITY VALIDATION: priority/normal present, single, correct (default band for sound feature work). FIXES I APPLIED: none needed. REMAINS: its scoped slice under #1891; no Drewry decision needed."""
    },
    1929: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: remainder is exactly named — slice 3, tracked by open child #15845.
"""
        + DUAL
        + """
REMAINS: slice 3 via #15845; no Drewry decision needed.""",
    },
    1927: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: honest tracker state — the deterministic ladder is complete; the model-backed remainder is named as blocked (a blocked issue keeps its intrinsic band under the #9199 model).
"""
        + DUAL
        + """
REMAINS: the model-backed remainder when its gate clears; no Drewry decision needed.""",
    },
    1925: {
        "remove": ["status:to-do"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: current triage in-thread.
PRIORITY VALIDATION: priority/low present, single, correct — polish-band item ("nice to have; do when convenient").
GAPS: carried the legacy label `status:to-do`, which is not in the repo's current label set, alongside status/triaged.
FIXES I APPLIED: removed the legacy `status:to-do` label; status/triaged stands.
REMAINS: its scoped slice under #1891; no Drewry decision needed.""",
    },
    1915: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: complete, triaged scope. PRIORITY VALIDATION: priority/normal present, single, correct. FIXES I APPLIED: none needed. REMAINS: its scoped slice; no Drewry decision needed."""
    },
    1911: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: complete, triaged scope. PRIORITY VALIDATION: priority/normal present, single, correct. FIXES I APPLIED: none needed. REMAINS: its scoped slice; no Drewry decision needed."""
    },
    1900: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: super-tracker with children maintained. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: its open children; no Drewry decision needed."""
    },
    1892: {
        "add": ["kind/design"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: clear two-half state — the testing-strategy half is fully closed; the docs half is open via #1888/#1890/#1900.
PRIORITY VALIDATION: priority/low present, single, and correct for a docs/testing-strategy design item.
GAPS: carried NO kind/* label, though the issue is unambiguously a design task ("design a comprehensive docs and testing strategy").
FIXES I APPLIED: added kind/design.
REMAINS: the docs-strategy half via its children; no Drewry decision needed.""",
    },
    1891: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: tracker with accurate child accounting (5 of 9 children closed; open children #1925/#1927/#1929/#1931 — I validated their priority bands in this same pass, resolving two same-day dual-band collisions). PRIORITY VALIDATION: priority/normal, single, correct for the parent tracker. FIXES I APPLIED: none needed here. REMAINS: the four open children; no Drewry decision needed."""
    },
    1890: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: tracker in current shape. PRIORITY VALIDATION: priority/low + kind/tracker, single band, correct. FIXES I APPLIED: none needed. REMAINS: its children; no Drewry decision needed."""
    },
    1889: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: tracker with current triage. """
        + DUAL
        + """ REMAINS: its children; no Drewry decision needed.""",
    },
    1888: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: current state recorded in-thread. GAPS: carries two status labels (status/in-progress and status/triaged) — I left both: work has started and the triage record is the operative history; neither is plainly wrong. PRIORITY VALIDATION: single band, correct. FIXES I APPLIED: none. REMAINS: its scoped docs slice under #1892; no Drewry decision needed."""
    },
    1887: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: tracker with current triage. """
        + DUAL
        + """ REMAINS: its children; no Drewry decision needed.""",
    },
    1885: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: tracker with current triage. PRIORITY VALIDATION: single band, correct. FIXES I APPLIED: none needed. REMAINS: its children; no Drewry decision needed."""
    },
    1884: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: its convention output is already adopted — recorded as pkgs/mcpx/docs/decisions/0006-ttl-touch-on-read.md. """
        + DUAL
        + """ REMAINS: tracker close-out when its last child lands; no Drewry decision needed.""",
    },
    1877: {
        "remove": ["status:to-do"],
        "add": ["status/triaged"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: repeatedly triaged with the value gate stated (C ABI + WASM rungs unbuilt, value-gated).
PRIORITY VALIDATION: priority/low, single, correct — speculative rungs, "do when convenient."
GAPS: carried the legacy label `status:to-do` (not in the repo's current label set) and no current status/* label.
FIXES I APPLIED: removed legacy `status:to-do`; added status/triaged.
REMAINS: the unbuilt rungs, only if the value case is made; no Drewry decision needed.""",
    },
    1862: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: the culprit is settled (macOS dirhelper) and the code fix landed in dezren39/nix — the diagnosis half is fully documented.
FIXES I APPLIED: none needed — labels accurate.
REMAINS: FOR DREWRY (hands) — the sudo home-manager rebuild on the Mac and the laptop that applies the landed fix. Part of the #12234 hands set."""
    },
    1861: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: ready-scoped slice; status/ready accurate. PRIORITY VALIDATION: priority/low, single, correct. FIXES I APPLIED: none needed. REMAINS: pickup as scoped; no Drewry decision needed."""
    },
    1858: {
        "remove": ["priority/normal"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: remainder exactly named — item 5, which flows through #2841. """
        + DUAL
        + """ REMAINS: item 5 via #2841, itself gated on #730; no Drewry decision needed.""",
    },
    1850: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the gate is stated honestly — closed until a third statistics source/writer exists. PRIORITY VALIDATION: priority/low, single, correct. FIXES I APPLIED: none needed. REMAINS: revisit only when a third source exists; no Drewry decision needed."""
    },
    1831: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: actively landing slices — the S3c tap-relay landed today (PR #16630, merged 2026-11-29); this issue is also the named gate for #1826 and #795.
PRIORITY VALIDATION: single band verified; as a hard blocker for #795/#1826 it inherits their pressure under the #9199 model, but both dependents are themselves low/normal band, so no escalation is warranted.
FIXES I APPLIED: none needed.
REMAINS: the remaining S3 slices; the phone leg proof feeds #795. No Drewry decision needed."""
    },
    1826: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the VM NAT leg has landed; the native blocked_by edge to #1831 (open) is verified in place; a blocked issue keeps its intrinsic band (#9199) and its band is single and correct. FIXES I APPLIED: none needed. REMAINS: the phone leg, after #1831's remaining slices; no Drewry decision needed."""
    },
    1817: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: index epic with children enumerated (#1810/#1811/#1813 open). FIXES I APPLIED: none needed on the epic itself (child-level fixes applied on #1811/#1813 in this pass). REMAINS: its children; the physical head of the chain is #1810 (Drewry hands)."""
    },
    1813: {
        "remove": ["status:to-do"],
        "edges": [1810],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: the dependency is named in text and triage; status/blocked is accurate.
GAPS: carried the legacy label `status:to-do` (not in the current label set), and the text-named blocker #1810 had no native blocked_by edge.
FIXES I APPLIED: removed legacy `status:to-do`; added the native blocked_by edge to #1810 (verified open).
REMAINS: work after #1810's physical inventory pass (Drewry hands).""",
    },
    1811: {
        "edges": [1095, 1096],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: scope and prerequisites are named in text and triage.
GAPS: the text-named physical prerequisites (#1095 core-machine stats, #1096 remaining-machine stats) had no native blocked_by edges.
FIXES I APPLIED: added native blocked_by edges to #1095 and #1096 (both verified open).
REMAINS: work after the on-site inventory passes (Drewry hands, Osseo).""",
    },
    1810: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: the gate is stated plainly — the physical on-site inventory pass over the ~12 basement machines under epic #1080.
FIXES I APPLIED: none needed — labels accurate; I added the missing native edges from its dependents (#1811, #1813) in this pass rather than an edge here (the gate is physical, not an issue).
REMAINS: FOR DREWRY / hands — the on-site inventory pass; it heads the chain for #1811/#1813 and the #2179 remainder."""
    },
    1752: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: criteria accounting is explicit — 1, 2, 4, 5 met. FIXES I APPLIED: none needed. REMAINS: criterion 3 (reboot proof) rides the #6816 laptop-off drill; no Drewry decision needed."""
    },
    1744: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: state recorded in-thread. FIXES I APPLIED: none needed — status/in-review + queue/parked left as the recorded state. REMAINS: its review outcome; the comments-enable half completes on Drewry's next laptop rebuild."""
    },
    1687: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: verified down to the last step — criteria 1 and 4 verified done; criterion 3 was live-verified by lane 0640-T today.
FIXES I APPLIED: none needed.
REMAINS: FOR DREWRY / hands — the sole remainder is the physical AC-unplug test, or your waiver of it. Everything else is proven."""
    },
    1672: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: complete scope and triage (pool-flag promotion test).
PRIORITY VALIDATION: this issue carried two bands earlier today (normal + low); verified live in this pass that it now carries exactly one — priority/normal — which is the right call on the merits: a measured pool-routing promotion test is ordinary sound work, not polish. No change needed from me.
FIXES I APPLIED: none needed.
REMAINS: its scoped measurement slice; no Drewry decision needed."""
    },
    1658: {
        "remove": ["status/in-review"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: complete record.
GAPS: carried THREE status labels (status/in-review, status/blocked, status/triaged); nothing is in review — the blocked state is the operative one.
FIXES I APPLIED: removed status/in-review; status/blocked + status/triaged stand.
REMAINS: its gate, as recorded in-thread; no Drewry decision needed.""",
    },
    1657: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: actively in flight — the lane-share verb implementation is PR #16816, open and awaiting merge review. FIXES I APPLIED: none needed. REMAINS: merge of PR #16816, then the follow-on slices; no Drewry decision needed."""
    },
    1528: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the bug is documented with its owning surface (the read-lane gap). FIXES I APPLIED: none needed — labels accurate. REMAINS: the fix belongs to the primary-seat/stewardship instruction layer rather than this repo's code; recorded here so a pickup lane does not re-investigate. No Drewry decision needed."""
    },
    1480: {
        "remove": ["status/in-progress", "status/parked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass.

STRENGTHS: complete record — the harness itself landed via PR #14319.
GAPS: carried THREE contradictory status labels (status/in-progress, status/blocked, status/parked).
FIXES I APPLIED: removed status/in-progress and status/parked; status/blocked stands — the remainder is wiring the landed harness into the external orchestrator job, which is outside this repo and still outstanding.
REMAINS: the external-orchestrator wiring; no Drewry decision needed.""",
    },
}
