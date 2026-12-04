P = "Census 2026-11-29 (Felix):"
CEN = "concurring with the parallel census note (lane CEN-C01) already on this thread, whose claims I verified against live state in this pass."
ITEMS = {
    1173: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the audit machinery is healthy (bin/check-pool-ordering.mjs passes 21/21 on main; the stewardship audit block is live) and the blocker is pinned exactly — across four validation attempts the live plan store carries no resetAt instant anywhere, so expiry-ordering validation has nothing to validate. PRIORITY VALIDATION: priority/high, single, correct (P1 by the body's own ordering; important and time-sensitive). FIXES I APPLIED: none needed. REMAINS: the producer-side fix (record reset instants in the plan store), then the audit validates end-to-end; queue task 22745 tracks the recheck. No Drewry decision needed."""
    },
    1149: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: Stage-2 epic with accurate child accounting — closed children #1159/#1177; open remainder each with a named blocker (#1173 upstream data; siblings routed). PRIORITY VALIDATION: priority/high, single, correct. FIXES I APPLIED: none needed. REMAINS: its open children; no Drewry decision needed."""
    },
    1111: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: implementation is LANDED — PR #2987 (Modal + Bitwarden extractors, merged 2026-10-31) and PR #14751 (repeatable Bitwarden SM count collector, merged 2026-11-25), with dated readings recorded in-thread. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: one datum only — the Bitwarden Secrets Manager plan name (a console read); everything else is done. No Drewry decision needed."""
    },
    1106: {
        "edges": [1098],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: correctly held — user/owned + mode/physical hard stop, re-validated repeatedly; queue workers must not touch it.
GAPS: the layout half's dependency on the node selection (#1098, via epic #1080) was named in text but had no native blocked_by edge.
FIXES I APPLIED: added the native blocked_by edge to #1098 (verified open).
REMAINS: FOR DREWRY / hands — the basement cleanup and rack layout itself, in Osseo; the layout sketch can be drafted once #1098's node selection exists.""",
    },
    1105: {
        "edges": [1104],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: scope is current — Drewry's 2026-11-04 refinement (panel review + full-build-out load calculation) is recorded in the checklist; this is the execution ticket for the electrician goal (goal_55d3136785c6).
GAPS: the named blocker #1104 (electrician selection) had no native blocked_by edge.
FIXES I APPLIED: added the native blocked_by edge to #1104 (verified open).
REMAINS: FOR DREWRY — the electrician visit itself; no agent does electrical work. This issue tracks the visit, load-test results, and photos.""",
    },
    1104: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — user/owned by the body's own terms (Drewry owns the vendor relationship and payment); the fleet side is preparatory only (quote comparisons, scheduling tracking under goal_55d3136785c6). FIXES I APPLIED: none needed here (I added the missing native edge from its dependent #1105 in this pass). REMAINS: FOR DREWRY — choose an electrician and set a work date; acceptance records both here and on the electrician goal."""
    },
    1102: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — the native blocked_by edge to #1100 (open) is verified in place (added by the #14863 audit, 2026-11-25); acceptance also needs live KVM-reachable machines incl. a deliberate-drift test. FIXES I APPLIED: none needed. REMAINS: build the standing KVM verification once #1100's golden baseline lands; no Drewry decision needed beyond the physical chain."""
    },
    1101: {
        "edges": [1100],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: correctly blocked; re-verified 2026-11-28 (task 18072) — acceptance needs on-site firmware/settings application with BIOS/BMC screenshots.
GAPS: the named blocker #1100 (golden baseline) had no native blocked_by edge from this issue.
FIXES I APPLIED: added the native blocked_by edge to #1100 (verified open).
REMAINS: FOR DREWRY / hands — the on-site application pass, after #1100 (itself gated on #1099's physical capture).""",
    },
    1100: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — the native blocked_by edge to #1099 (open) is verified in place; the gate was re-verified firsthand 2026-11-28 (task 14118). FIXES I APPLIED: none needed. REMAINS: once #1099's matrix lands, this is online work — target versions + every shared setting value, Dell divergences as named exceptions. No Drewry decision needed beyond the physical capture."""
    },
    1099: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked, and it is the head of the #1081 chain (#1100 waits on this matrix; #1101/#1102 wait on #1100). The blocker is physical, not a pending decision: per-machine BIOS/BMC versions and full settings captures can only come from powered machines via KVM (triage task 18070). FIXES I APPLIED: none needed. REMAINS: FOR DREWRY / hands — the on-site KVM capture session for the core fleet."""
    },
    1098: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — native blocked_by edges to all three inventory inputs (#1095/#1096/#1097, all open) are verified in place (added by the #14863 audit, 2026-11-25). The ranking itself is online effort/s work and can start the moment the inputs land. FIXES I APPLIED: none needed. REMAINS: the ranking + first-node list once the physical inventory lands (Drewry hands); acceptance also requires linking the consuming epics (2, 4, 5, 6)."""
    },
    1097: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: half done — the switch-gear half is already recorded in doc/inventory/routing-and-switching.md (Celestica DX010 x4, Mellanox SX6036, Arista 7050QX). FIXES I APPLIED: none needed. REMAINS: FOR DREWRY / hands — the NIC model + negotiated link speed from powered, linked gear, in the same on-site session as #1095/#1080 (hands item confirmed in the #12234 sweep)."""
    },
    1096: {
        "add": ["status/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: correctly held as a hands item — on-site inventory of the non-core machines plus model/serial/SMART/firmware for the 8 boxed HDDs; Drewry has deferred it until the Threadrippers/cluster exist (ledger lab-hdds-smart-1096; re-verified 2026-11-27, task 25463).
GAPS: carried NO status/* label, unlike its siblings #1095/#1097.
FIXES I APPLIED: added status/blocked for family consistency.
REMAINS: FOR DREWRY / hands — the on-site pass, on the deferred schedule recorded above.""",
    },
    1095: {
        "add": ["status/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: confirmed physical/on-site only by four separate triages (tasks 2362/16958/18066/24966) — power each core Threadripper, confirm boot, fill its inventory record from live OS/BMC/KVM data with photo verification. No agent route and no splittable slice.
GAPS: carried NO status/* label, unlike its sibling #1097.
FIXES I APPLIED: added status/blocked for family consistency.
REMAINS: FOR DREWRY / hands — the on-site power-on session in Osseo; it feeds #1098's ranking and the #2179 remainder.""",
    },
    1093: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: parked by design — the body declares the ESP32 wing deliberately unresourced ahead of the core build (Drewry, 2026-10-20); zero sub-issues, no implementing PR; verdict re-confirmed today by lane 2052-C. PRIORITY VALIDATION: priority/low, single, correct — and not escalated by age (#9199). FIXES I APPLIED: none needed. REMAINS: the first sensor slice only if pursued, after the core build; no Drewry decision needed."""
    },
    1092: {
        "add": ["status/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: correctly blocked — native blocked_by edges to #1087 and #1088 (both open) are verified in place; the verdict of record (2026-11-09) has been re-confirmed six times through 2026-11-27.
GAPS: carried no status/* label despite the verified blocked state.
FIXES I APPLIED: added status/blocked.
REMAINS: deploy the ID app via FluxCD once the platform (#1087) and platform services (#1088) exist; no Drewry decision needed.""",
    },
    1091: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: umbrella epic with the remainder honestly routed — the OCI half sits with child #4904 (blocked/escalated on Oracle's free-tier tenancy ticket CPCOE-29381 lineage); the egress half is routed via design child #5030 and implementation children incl. #5203. FIXES I APPLIED: none needed. REMAINS: FOR DREWRY — design child #5030 awaits your review ratification (design PR #8399 merged); the OCI half is external (Oracle ticket). No other decision needed."""
    },
    1090: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: correctly blocked — native blocked_by edges to #1087/#1088 (both open) verified in place, and re-verified fresh today by two independent lanes (0640-T's decision record and lane code-g's gate check). PRIORITY VALIDATION: priority/high, single, kept — observability/backup is important programme work; blocked status does not change its intrinsic band (#9199). FIXES I APPLIED: none needed. REMAINS: dashboards + restore drills once epics 7/8 land; the power-return exercise may schedule a physical power test with Drewry. No decision needed now."""
    },
    1088: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — native blocked_by edges to #1085/#1087 (both open) verified in place; one acceptance item is already done: the object-storage decision was recorded 2026-11-24 (SeaweedFS as Cozystack ships it is the platform S3 layer; RustFS not adopted in-platform; evidence PR #13990). FIXES I APPLIED: none needed. REMAINS: the platform services themselves, after #1087/#1085; no Drewry decision needed."""
    },
    1087: {
        "add": ["status/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: correctly blocked — the native blocked_by edge to #1086 (open) is verified in place; triage task 25455 (2026-11-27) concurs.
GAPS: carried no status/* label despite the verified blocked state (its dependents #1088/#1090/#1092 carry it).
PRIORITY VALIDATION: priority/normal kept — correctly sequenced in the cluster programme; as a hard blocker for high-band #1090 it inherits pressure, but the whole chain waits on the same physical root gate, so no band change is warranted.
FIXES I APPLIED: added status/blocked.
REMAINS: Cozystack install once #1086's Talos nodes exist; no Drewry decision needed.""",
    },
    1086: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — native blocked_by edges to #1080/#1083/#1085 (open) verified in place (the #1084 edge points at a closed issue and is harmless history). The online half is settled: the heterogeneous-drive question closed via PR #5052 and the Phase 1 design head #14016 closed 2026-11-26. FIXES I APPLIED: none needed (status/blocked + status/parked both present; the blocked state is operative, the park records the programme sequencing — neither is plainly wrong). REMAINS: bootstrap the first nodes from committed config once the physical chain lands, incl. the teardown-rebuild drill; no Drewry decision needed."""
    },
    1085: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — native blocked_by edges to #1080/#1083 (open) verified in place. FIXES I APPLIED: none needed. REMAINS: FOR DREWRY / hands — install the 8 boxed HDDs and assemble the tiers on site; the online parts (design validation, per-drive records) need the hardware present first."""
    },
    1083: {
        "remove": ["status/needs-triage"],
        "add": ["status/blocked"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: programme state is current — 1 of 4 sub-issues closed (#1103); open children #1104/#1105/#1106 all correctly held as Drewry-owned physical work; the 2026-11-27 program-tending check-in is accurate.
GAPS: carried status/needs-triage although the epic has been triaged repeatedly and its state is fully recorded.
FIXES I APPLIED: removed status/needs-triage; added status/blocked (the first acceptance item — an engaged electrician, child #1104 — is a Drewry-owned step).
REMAINS: FOR DREWRY — the electrician engagement (#1104) unblocks this epic's chain.""",
    },
    1081: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked — native blocked_by edge to #1080 (open) verified in place; the remainder is already split into #1099-#1102 (I added two missing native edges among those children in this pass: #1101->#1100, and confirmed #1100->#1099 / #1102->#1100). FIXES I APPLIED: none needed here. REMAINS: the firmware audit chain, after #1080's inventory (Drewry hands)."""
    },
    1080: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: correctly blocked, and the blocker is named precisely (triage task 18055): power on one Threadripper host and make its BMC/KVM reachable. The inventory design/templates half is online and done; collection needs powered machines. FIXES I APPLIED: none needed. REMAINS: FOR DREWRY / hands — the power-on session; this epic's inventory feeds #1081/#1085/#1086 and the #1098 ranking."""
    },
    1072: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: all three acceptance criteria are met — Bevy adopted as the stack (2026-11-26 decision), the scope boundary vs F13.6/#788 stated, and the first implementation #15022 filed with merged slices. PRIORITY VALIDATION: priority/low, single, correct for a long-term idea. FIXES I APPLIED: none needed — and NOT closed: Drewry's coordination text on this issue keeps it open as the tracked idea, so the close call is his, not the census's. REMAINS: the live-launch proof stays with #15022's line; the idea record itself awaits Drewry's disposition."""
    },
    1071: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the idea is adopted-in-flight — pkgs/id/crates/id-tui-shell has landed (capability-statement slice); the design note and the Phase 13 shell-contract relationship (#783, closed) are recorded. PRIORITY VALIDATION: priority/low + status/idea-tracked, correct. FIXES I APPLIED: none needed — like #1072, this stays open as the tracked idea under Drewry's coordination text; not a census close. REMAINS: implementation continues under its own slices; no Drewry decision needed."""
    },
    1055: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the checklist state is honest — the ChatGPT read is complete and recorded; the remaining checks are enumerated with their sources. PRIORITY VALIDATION: priority/low, single, correct for tracker close-out checks. FIXES I APPLIED: none needed — status/blocked + user/escalated accurately reflect the remainder. REMAINS: FOR DREWRY / hands — the remaining reads need signed-in consoles or the Wispr app (no approved agent route; the 2026-11-19 park record stands). Each closes with a dated, sourced read recorded in both tracker documents."""
    },
    1054: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: this issue is a complete pickup packet — the unblock is one named action and the parser-verification steps follow it. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: FOR DREWRY — one sign-in at open-design.ai/cloud/login in a LAPTOP browser (~2 minutes). The sandbox-browser session the body cites expired 2026-11-02, so the laptop sign-in is the sole unblock; the issue carries user/owned and lanes do not work it. (Related: the #1054 sizing question for #1263 is also yours when you next review it.)"""
    },
    1047: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the roll-up is now current — children CLOSED: #1049/#1056/#1057/#1115/#1116/#1118; still OPEN: #1055 (blocked on signed-in reads), #1054 (Drewry sign-in), #1111 (one datum from done), #1173/#1270 under #1149's line. The body's original children list is stale (it says all OPEN at curation) — this comment supersedes it. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed. REMAINS: the open children above; the only Drewry items are #1054's sign-in and #1055's console reads."""
    },
    902: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: much of the machinery is built and verified — the weekly dns-backup-weekly cron produces dated snapshots in the seed format (verified firing 2026-11-08), renewal/cost history appends per cycle, and the <=45-day renewal-window alert section is emitted every run. PRIORITY VALIDATION: priority/normal, single, correct. FIXES I APPLIED: none needed — status/parked + queue/parked are accurate. REMAINS: time-gated verification only — the park runs until 2026-12-27: a second post-2026-11-08 renewal observation, the first 1110x.de renewal-window alert firing, and the two Porkbun credential blockers recorded in-thread. No Drewry decision needed."""
    },
    795: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: exemplary body — the original two-network blocker was WITHDRAWN by Drewry's 2026-10-28 ruling (phone leg + VM lab instead), the emulated leg is DONE (C2 NAT lab, #4984/PR #5665, recorded 2026-11-04 and labelled emulation, never as real-network numbers), and the native blocked_by edge to #1831 (open) is verified in place. PRIORITY VALIDATION: priority/low kept — the remaining phone leg is a single gated test run; blocked items keep their intrinsic band (#9199). FIXES I APPLIED: none needed. REMAINS: the phone leg only — Drewry runs it himself per the 2026-10-28 ruling, once #1831's Android PoC is ready. No new decision needed."""
    },
    794: {
        "edges": [795],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: remainder is pinned precisely — acceptance item 2 is DONE (relay kit tunnel mode on a real host, 2026-11-16: Cloudflare Tunnel poc-794-relay, /ping 200, /generate_204 204, KillSignal=SIGINT clean stop, full cleanup recorded).
GAPS: the remaining live matrix depends on the #1826/#795 two-network work (named in triage), but no native blocked_by edge existed.
FIXES I APPLIED: added the native blocked_by edge to #795 (verified open; #1826 is #795's own plan parent and is named here for the pickup lane).
REMAINS: item 1 (owner inputs) and item 3 (the C2 matrix on real networks) — FOR DREWRY when the phone leg is run; the code-side harness stays ready and must not be marked passed without the live run.""",
    },
    730: {
        "remove": ["status/in-review"],
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """

STRENGTHS: workstream 1 (config validation) is DONE (2026-10-24, loads clean under OpenCode v2); workstream 2's state is honestly recorded — not started, and the first slice packet was parked twice for packet-scope repair (tasks 25977), most recently re-verified 2026-11-28. This issue is also the native blocker for #2841 (edge verified in place).
GAPS: carried THREE status labels (status/in-review, status/parked, status/triaged); nothing is in review — the parked state is operative.
FIXES I APPLIED: removed status/in-review; status/parked + status/triaged stand.
REMAINS: repair the slice-1 packet scope (the mcpx dogfood-plugin sync conflict recorded in-thread), then the plugin ports in dependency order (mcpx bridge first); also the workstream-1 remainder — the accepted-but-ignored v1 fields listing with keep/drop decisions. No Drewry decision needed.""",
    },
    557: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: criteria accounting is exact — the per-world memory budget with refusal tests landed (#4628) and the checkpoint/eviction/reopen integrity assertion passed for all 100 active worlds; the sole open criterion is p99 latency (latest merged measurement 4,549 ms vs the 50 ms target, PR #10002, recorded in pkgs/id/benches/baseline.txt). PRIORITY VALIDATION: priority/high kept — this is a Phase-12 gate metric, important by the programme's own ordering (the `now` label agrees); not an age escalation. GAPS: the queue packet was typed small_fix for what is a size-L performance investigation — recorded in-thread as a packet defect (2026-11-17); a pickup must re-scope, not re-file. FIXES I APPLIED: none needed (the legacy `enhancement` label duplicates kind/feature but is harmless; left in place). REMAINS: the p99 investigation at size L; no Drewry decision needed."""
    },
    194: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass. STRENGTHS: the source-reading half is settled in merged PR #3768 (old-style V2 invite single-use documented; closed-source server-side behavior recorded as accepted unknowns), and the local rules (expiry, single use, revocation, freshness) are implemented and tested. FIXES I APPLIED: none needed — status/blocked + user/escalated are accurate. REMAINS: FOR DREWRY / hands — one genuine signed accept sample from a team invite using an already-authenticated Keybase client (no Keybase executable exists on the laptop; a fixture must not be synthesized). With that sample, the golden test can be added and this closes; it gates P6.3/P6.4."""
    },
    176: {
        "comment": P
        + """ full re-read (body, labels, all comments, edges) in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: the stale filing numbers (113 passed / 17 failed) are superseded — a fresh per-spec inventory exists (2026-11-25, run 45535874984: autosave 4 failures + 1 flaky, navigation 1, websocket 6, world-surface 4), and fixes have landed since (per-spec server isolation #229/PR #987; the navigation selector fix verified 2026-11-27). PRIORITY VALIDATION: priority/high kept — a failing E2E suite is a CI-track bug, "important and time-sensitive" while the suite is red; the user/review label is noted and the band is NOT changed by this lane. FIXES I APPLIED: none needed — status/parked + status/triaged reflect the recorded state. REMAINS: the remaining per-spec failures from the 2026-11-25 inventory, worked spec by spec; no Drewry decision needed."""
    },
    24: {
        "comment": P
        + """ verified firsthand in the CODE-6 recovery pass, """
        + CEN
        + """ STRENGTHS: this is the Renovate Dependency Dashboard — a bot-maintained, self-updating index (last bot update 2026-11-26); it is not a pickup-and-resolve task and lanes do not edit the bot-owned body. PRIORITY VALIDATION: priority/low, single, correct. FIXES I APPLIED: none needed, and NOT closed — the dashboard stays open by design while Renovate runs. REMAINS: the actionable content is the Rate-Limited checkbox list (ticking a box forces that update PR's creation) and the one flagged deprecation (@starfederation/datastar, no replacement available); dependency updates flow through Renovate's own PRs under the daily-maintenance epic. No Drewry decision needed."""
    },
}
