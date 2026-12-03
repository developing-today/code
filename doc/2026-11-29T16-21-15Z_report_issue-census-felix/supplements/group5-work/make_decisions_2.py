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
    8583,
    f"""{HDR}
- STRENGTHS: The replica itself is implemented (local SQLite coordination replica, merged PR #12692), and today's decision:v1 record (posted twice — a duplicate worth knowing about) assesses the remainder precisely: production claim selection and replica population/refresh semantics are required for the replica to function during database-down conditions.
- GAPS: The label state contradicted the decision record: that record concludes "this is a design-level gap, not a queue-side blocker" (FDR-0013), yet status/blocked still stood.
- FIXES I APPLIED: Removed status/blocked, per the decision record's own conclusion. The native blocked_by edge to #8581 stays — slice 3's contract is a genuine dependency for the db-degraded mode, and the decision did not dispute it. priority/high stands.
- REMAINS: The design work itself: specify production claim selection + replica population/refresh semantics, then wire them. Pickup-ready as a design-then-implement slice under parent #8575.""",
    remove_labels=["status/blocked"],
)

c(
    7938,
    f"""{HDR}
- STRENGTHS: Implementation home with the design of record linked in the body (#5780 design doc), the product shape summarized in one paragraph (thick local-first client, Kotlin/Compose shell around a Rust client-only core, hardware-backed Ed25519 where a real-device spike proves it), and slices tracked as children.
- GAPS: None structural. Slice state (2026-11-27): slice 1 complete; slice 2 (identity/enrollment spike, child #15842) implemented — PR #15856 opened with the Keystore verdict and envelope-fallback default, with owed on-device confirmation runs named in the spike record; slice 5 still gated on #1831.
- FIXES I APPLIED: None needed — priority/normal, kind/feature, status/in-progress all accurate.
- REMAINS: Nothing — pickup continues on the child slices (#15842's review/merge next); this tracker closes when the v1 slices land.""",
)

c(
    7849,
    f"""{HDR}
- STRENGTHS: Most of the #5874 §8 scope has landed with receipts: event kinds/folds, acceptance plumbing and stale-base review (PRs #14895, #15294), terminal text/CLI flows (PRs #15292, #15384). The decision record (PR #7848) is the named oracle, and the body's timing note is honest (prioritisation is a separate decision, possibly months out — hence priority/low).
- GAPS: The sole remainder — the GUI half of §8 item 3 (talk-page resolution markers + proposal review) — has a real detail gap, found by the 2026-11-27 packet checkpoint: pkgs/id/crates/id-web has NO talk-page route or page, and pkgs/id/web has no talk-page UI, so there is nothing to render a ThreadProjection into yet. Supplying the missing detail here: the GUI slice must be re-scoped as (a) a talk-page route + page shell in id-web/id web, then (b) resolution markers + proposal review rendering on it. It cannot be picked up as a single rendering slice until (a) exists.
- FIXES I APPLIED: None to labels (priority/low + kind/feature accurate). This comment adds the re-scoping detail above.
- REMAINS: File/claim slice (a) when the #5874 timing decision activates this track; (b) follows. No Drew decision needed beyond the standing prioritisation call.""",
)

c(
    7574,
    f"""{HDR}
- STRENGTHS: Scope is crisply bounded (per-world budgets, control-traffic priority, grant-time admission control) with the design section pinned (#5787 §4), and the trigger discipline is exemplary: trigger T3 has been re-verified firsthand twice on 2026-11-28 and has NOT fired.
- GAPS: None. The wait is the design: T3 requires phases 1–2 landed plus a recorded spill-host fairness case (a host actually holding >1 spilled world); #7572 and #7573 are still OPEN and #5685 has no fairness case recorded.
- FIXES I APPLIED: None needed — priority/low, kind/enhancement, status/parked + status/waiting-dependency all accurate.
- REMAINS: Nothing until T3 evidence appears; then reproduce the design #5787 §7 oracle first, per the recorded wake condition.""",
)

c(
    6827,
    f"""{HDR}
- STRENGTHS: Empirically verified facts (CLI v1.0.33 on scratch DBs: no rename verb, forks inherit mode, the export/import conversion procedure), and delivery is tracked honestly: acceptance 1 MET (the canonical rule "every new fleet Turso DB is born --tursodb" is the headline of `doc/fleet/turso-databases.md`, landed 2026-11-08), and the runbook slice landed 2026-11-28 (PR #16435: --tursodb on all three runbook creation commands; 3 bare creates → 0).
- GAPS: None. The tracker remains open for one external reason: the holdout conversions + the absence of a native verb.
- FIXES I APPLIED: None needed — priority/low + kind/infrastructure accurate.
- REMAINS: Nothing until Turso ships a rename/mode-convert verb; then the holdout DBs convert without export/import. External wait, no Drew decision.""",
)

c(
    6816,
    f"""{HDR}
- STRENGTHS: Drew's #1258 rulings are quoted in the body (all PM-stack state to Supabase muse-dev2, nothing laptop-only, tested cold restore within 4h, backup cadence), acceptance is checkboxed, and the routine/backup dependencies are explicitly consumed-not-duplicated (#1514, #3869).
- GAPS: The remainder's ownership was only in the thread: all code-shaped slices are merged on main and the acceptance artifacts exist; the live cutover + first laptop-off drill are owned by #15008 (OPEN, status/blocked), gated on the #1752 end-state decision and a provisioned replacement target + ops window. No native edge recorded that chain.
- FIXES I APPLIED: Added a native blocked_by edge to #15008 so the cutover gate is machine-readable. priority/high stands (Drew's standing rulings).
- REMAINS: Drew: the #1752 end-state decision; then #15008's cutover + drill window. Nothing code-shaped remains here.""",
    add_blocked_by=[15008],
)

c(
    8231,
    f"""{HDR}
- STRENGTHS: Precise compaction contract from the merged design (PR #8225 §8): successor-shard re-pack under §4 rules, whole-shard deletion only when every version is retired, never edit in place, tombstones stay in hot metadata per #6026 §4.4 — with a byte-identical-restore acceptance via cold-roundtrip-verify.
- GAPS: It carried no kind/* label, and its gate ledger needed today's state: the fan-in edges are #8227 (now CLOSED), #8229 (now CLOSED), #8230 (OPEN); the fourth named gate #6041 is CLOSED and satisfied. The sole remaining prerequisite is #8230 — which this census just unblocked (its own prerequisites closed), so the chain is finally moving.
- FIXES I APPLIED: Added kind/feature. status/blocked correctly stays while #8230 is open.
- REMAINS: Nothing — pickup order is now mechanical: land #8230 (cold-roundtrip-verify), then this compaction slice per design §8.""",
    add_labels=["kind/feature"],
)

c(
    6307,
    f"""{HDR}
- STRENGTHS: Outline step with an explicit entry condition and deliverable (refined outline + next-step breakdown), correctly chained: native blocked_by edge to #6306 (OPEN) verified present.
- GAPS: None. The chain state, verified 2026-11-27: #6304 (v1, in review) → #6305 (v2) → #6306 (v3) → this v4. No design work is appropriate here until #6306's design lands.
- FIXES I APPLIED: None needed — priority/low, kind/feature, status/blocked + status/waiting-dependency all accurate for the chain tail.
- REMAINS: Nothing — this step's turn comes when #6306 closes with its design recorded.""",
)

c(
    6306,
    f"""{HDR}
- STRENGTHS: Same disciplined outline form as its chain siblings (entry condition, deliverable, F12.13 chaos scope: partition/heal, host death mid-session, replica lag with the journal as arbiter), with a native blocked_by edge to #6305 (OPEN).
- GAPS: Label tangles from earlier passes were fixed in today's census (contradictory status/needs-triage and queue/blocked removed by CEN-C05); on my recheck the remaining set — status/blocked + status/waiting-dependency — is coherent.
- FIXES I APPLIED: None needed after today's fixes — priority/low + kind/feature stand.
- REMAINS: Nothing — resume after #6305 closes with its design recorded; then this v3 outline is the pickup.""",
)

c(
    6305,
    f"""{HDR}
- STRENGTHS: The v2 outline scope is concrete (journal snapshot/compaction policy, presence and fan-out budgets, degradation ladder behind the #553 metrics), chained by a native blocked_by edge to #6304 (OPEN, status/in-review — the actively-worked chain head, PR #15906).
- GAPS: Two defects were fixed in today's census pass (CEN-C05): a duplicate priority pair (priority/low removed; priority/high stands as the immediate successor in the active ladder) and a stale queue/claimed from queue task 13039, which a 2026-11-29 stall record shows has sat claimed 20d+ by an ended lane. The queue-side claim itself is a queue matter, noted here for the record.
- FIXES I APPLIED: None needed after today's fixes.
- REMAINS: Nothing — when #6304's design lands, this v2 outline is the next pickup in the ladder.""",
)

c(
    6304,
    f"""{HDR}
- STRENGTHS: The ladder's active head: v1 design scope is measurable (generator + harness at 10x/100x world sizes; join/replay/frame/memory on laptop-class and server-class hosts; deliverable = design doc + first measured limits table), and open PR #15906 records the current many-worlds admission wall and the outstanding qualified server-class run.
- GAPS: Label pairs flagged by the 2026-11-25 graph-hygiene audit were resolved in today's census pass (duplicate priority pair and status pair cleaned; priority/high stands).
- FIXES I APPLIED: None needed after today's fixes — status/in-review is accurate while PR #15906 is open.
- REMAINS: The qualified server-class run to complete the limits table, then merge #15906; that unblocks #6305 (v2) down the ladder.""",
)

c(
    6277,
    f"""{HDR}
- STRENGTHS: Active core-topic umbrella with a live frontier: v1 #6287 and v2 outline #6288 CLOSED; the v4 step's entry condition was met and its design MERGED 2026-11-28 (PR #16496, `doc/2026-11-28T06-10-00Z_design_id6290_open_discovery_v4/`), with the next-step breakdown filed (#16499 subscription budgets, #16500 curator attestations, #16501 local reputation, #16502 hosted transparency/appeals under #1067).
- GAPS: None. v2 public-registry design #10712 remains OPEN with its prerequisites — that is the other live frontier thread, recorded in the 2026-11-27 revalidation.
- FIXES I APPLIED: None needed — priority/normal, kind/feature, status/triaged all accurate.
- REMAINS: Nothing — work proceeds on #10712 and the #16499–#16502 breakdown; this umbrella follows.""",
)

c(
    6073,
    f"""{HDR}
- STRENGTHS: Complete per-switch step list including the config-store establishment duty (this ticket creates the lab/switches/<hostname>/ home if none exists), and Drew's recorded sequence is in the body thread (2026-11-12: switches go in after the AP mesh and router work).
- GAPS: The sequencing predecessors were prose-only: the hands:v1 marker names them ("After #6067 and #6068 close") but no native blocked_by edges existed.
- FIXES I APPLIED: Added native blocked_by edges to #6067 (edge routing) and #6068 (mesh Wi-Fi), both OPEN. priority/normal, kind/chore, status/blocked stand.
- REMAINS: Drew, on-site, after #6067/#6068: rack Dell switch 1 (steps (a)–(f)) and record model, hostname, and management address here. Blocks #6077.""",
    add_blocked_by=[6067, 6068],
)

c(
    6071,
    f"""{HDR}
- STRENGTHS: The one ambiguity in Drew's dictation was settled by his own ruling (2026-11-05: "DXO10" = Celestia DX010; title/checklist corrected), the model-confirmation checkbox is done, and the remaining checklist is purely physical (rack/mount ×3, power + network, label each).
- GAPS: None in the record. Drew deferred the install on 2026-11-05 ("not today") with no date.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/blocked all accurate.
- REMAINS: Drew, on-site: install the 3 Celestia DX010 units and record the install here. No fleet lane can perform or verify it.""",
)

c(
    6070,
    f"""{HDR}
- STRENGTHS: The dictated item is preserved verbatim with the fleet's interpretation recorded openly ("four more rack units / items to rack — correct it here if wrong"), and the acceptance requires the four items to be identified on the ticket.
- GAPS: The four items are UNIDENTIFIED — the fleet cannot identify them remotely, and the recorded interpretation may itself be a dictation garble. That identification is the one owner action; everything else (rack, power/network, label) is on-site work at the same pass.
- FIXES I APPLIED: None needed — priority/normal + kind/chore accurate; no blocked status applies (the gate is identification, recorded here).
- REMAINS: Drew, on-site: name the four items (or correct the interpretation), rack them, and record what they turned out to be here.""",
)

c(
    6068,
    f"""{HDR}
- STRENGTHS: Small, complete physical ticket: rewire mesh nodes onto the new plant, verify coverage/roaming, record final placement + config changes. The old escalation gate is answered (Drew, 2026-11-12) and is not re-asked.
- GAPS: The sequencing was prose-only: the body says "after edge routing" and the thread names #6067 (edge routing + rewire) as the sequencing blocker, but no native blocked_by edge existed.
- FIXES I APPLIED: Added a native blocked_by edge to #6067 (OPEN). priority/normal + kind/chore stand.
- REMAINS: Drew, on-site, after #6067: rewire the mesh and record placement/config here. Sequencing for #6073 (switch 1) runs through this ticket.""",
    add_blocked_by=[6067],
)

c(
    5893,
    f"""{HDR}
- STRENGTHS: A design ticket with a two-confirmation acceptance, honestly tracked: confirmation 1 is DONE (the per-scenario tier table, derived from the landed #5892 catalogue by the §2 rules, recorded in the CI-tiering record via PR #15048).
- GAPS: None. Sole remainder: §5 confirmation 2 — per-metric scheduled bench numbers — waits on the first stored server-baseline/v1.0 run. That is an evidence gate, not missing specification.
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/blocked all accurate.
- REMAINS: The first stored server-baseline/v1.0 run; when it exists, confirmation 2 completes and this closes. No Drew decision needed.""",
)

c(
    5760,
    f"""{HDR}
- STRENGTHS: A real audit against Drew's rule ("any binaries we run should be built using Nix"), with the fleet binary's build provenance documented per copy (store-built brokers; laptop ~/.local/bin; sandbox ~/tools/fleet musl static-pie).
- GAPS: Label defects: no kind/* label, and the issue carried two priority labels (priority/high + priority/low). Substance: the tracked scope is DISCHARGED — all four tracked non-Nix pieces are CLOSED (#5343 laptop-agent rehome, #5604 search serve role, #5703 quota recorder, #5697 SSH recovery path), per today's CEN-C04 recheck. What remains is not repo work: (1) verify the sandbox binary refresh actually took (this seat's fleet binary has been pin-reverted and keeper-restored repeatedly — the drift is live), and (2) establish a deployed-binary drift check so lag is detected instead of audited by hand.
- FIXES I APPLIED: Added kind/infrastructure; normalized priority to priority/high (removed priority/low) — the remaining drift-check item gates every lane's tooling, as today's queue-leg work showed.
- REMAINS: (1) Verify the sandbox binary refresh; (2) land a deployed-binary drift check (keeper-side comparison against the keeper reference build is the natural home). Then this audit tracker can close.""",
    set_priority="priority/high",
    add_labels=["kind/infrastructure"],
)

c(
    5756,
    f"""{HDR}
- STRENGTHS: Measured problem statement (trips.jsonl n=1149: warm call p50 369ms with daemon work 1–11ms — transport ≈99% of cost) and real delivery: the mux implementation plus the step-5 acceptance harness (probe PR #15865; runner PR #16001, `scripts/fleet/proxy-mux-acceptance.sh`), loopback-verified (warm p50 ~115µs, 128 concurrent streams, 0 failures, 328/328 trip IDs).
- GAPS: None in the record. The four §6 LIVE thresholds remain unverified — they need the live sandbox↔laptop pair as the measurement venue, and the 2026-11-28 re-probe found the laptop reachable again after an unreachable interval.
- FIXES I APPLIED: None needed — priority/normal, kind/performance, status/in-progress all accurate.
- REMAINS: Run the acceptance harness against the live pair and record the four §6 thresholds here; then this closes. Venue item (live laptop window), not a Drew decision.""",
)

c(
    5755,
    f"""{HDR}
- STRENGTHS: Authoritative shard map in the body (29 TursoDB scan shards + 2 content stores, tier/chunk counts, the #5669 restore record as source), and delivery is substantially landed: slice 1 fan-out/merge/ShardedBackend (PR #6661), follow-ups #6662/#6664/#6665/#5668 CLOSED, #6666 serve/snapshot wiring merged via PR #11216 except its slice 3.
- GAPS: The sole remaining scope was named only in the thread: #11213 (persistent embedded replicas), with no native edge.
- FIXES I APPLIED: Added a native blocked_by edge to #11213 (OPEN). priority/normal + kind/feature stand.
- REMAINS: Nothing — this parent tracker closes when #11213 lands (same remainder as #6666 criterion 3).""",
    add_blocked_by=[11213],
)

c(
    5753,
    f"""{HDR}
- STRENGTHS: Unusually well-evidenced research/design: the archaeology actually found the artifacts (Drew's Dec-2023 pkgs/mappy/migrations/limit.kdl scratchpad; the two unadopted KDL Discussions #344/#362), Packet A is COMPLETE (kdl-rs fork vendored at pkgs/id/vendor/kdl via PR #14296, annotation slots + kdlx parse/lint verified on main), and Packet B1 slice 2a LANDED (PR #15749 merged 2026-11-27, diff verified confined to the vendored fork).
- GAPS: None found on recheck — the packet structure carries the remaining work.
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/in-progress all accurate.
- REMAINS: Nothing — pickup continues with the next packet/slice per the thread's packet map.""",
)

c(
    5715,
    f"""{HDR}
- STRENGTHS: Cleanly bounded follow-up: the producer side is built and verified (producer + 6/6 tests), the prerequisite contract (#3977) is CLOSED with the freshness /publish seam merged and verified intact on current main, and the scope guard is explicit (do not edit the external scheduler from this repo).
- GAPS: None in this repo. Sole remainder: apply the recorded step 2c (comment 6851269052) to the LIVE orchestration-pass schedule, plus next-run verification — that surface belongs to the external keep-the-four-repos-healthy goal/cron, not to developing-today/code and not to a person.
- FIXES I APPLIED: None needed — priority/normal + kind/feature accurate.
- REMAINS: The scheduler owner applies step 2c to the live orchestration-pass and verifies the next run publishes after durable commit. Flagged in my census report as a cross-surface item for the owning goal.""",
)

c(
    5203,
    f"""{HDR}
- STRENGTHS: Well-scoped measurement programme (authoritative per-direction WAN byte counter preserved across router reboots; provider metrics for Cloudflare/R2/Workers/Turso with measured-vs-estimate discipline; monthly report into the existing billing surface), parented to #5030 with the observability umbrella #1090 named.
- GAPS: The next-slice gate was decision-record-only: the 2026-11-22 decision:v1 blocks the next code slice on #1097 until physical evidence identifies the deployed WAN-facing NIC/interface (topology doc gates on #1080/#1097), and the body's own prerequisites are #1084 (addressing/fabric plan) + the #5030 design review — but no native blocked_by edge existed.
- FIXES I APPLIED: Added a native blocked_by edge to #1097 (the decision-named gate for the next slice). priority/normal, kind/infrastructure, status/in-progress stand.
- REMAINS: Physical evidence from the lab (deployed WAN NIC/interface, via #1097) unblocks the next slice; #1084 and the #5030 ratification proceed in parallel on their own issues.""",
    add_blocked_by=[1097],
)

c(
    5082,
    f"""{HDR}
- STRENGTHS: The symptom evidence is precise (four routes, ~12.0s empty-reply deaths with curl exit 52, the 5.1s degraded successes, /program HTML regrown to 1.16MB), the steward now watches these surfaces every run, and the queue disposition is merged_verified with the residual tracked in #10383 — this stays open as the umbrella tracker.
- GAPS: It carried no kind/* label, and (per CEN-C03's note today, which also added the missing priority/high) the body's evidence set is from 2026-11-03: nothing in the record confirms whether the ~12s empty-reply deaths still reproduce today.
- FIXES I APPLIED: Added kind/bug.
- REMAINS: First step for whoever picks this up: re-probe the four routes (/board, /api/board.json, /api/overview.json, /frag/overview) against the live aggregator and record timings here; if the deaths no longer reproduce, the umbrella can close against the #10383 residual; if they do, the fresh evidence restarts the fix track.""",
    add_labels=["kind/bug"],
)

c(
    5065,
    f"""{HDR}
- STRENGTHS: Complete, bounded scope: emit `babysitter-escalation:v1` on all three channels (cycle report, bound-issue agent note, queue-task park reason at ladder step 4) with the §4 field set from the #2021 design doc, so escalations become countable, routable, and auditable.
- GAPS: None found on recheck (CEN-C03 concurs today: scope and acceptance complete, no blocker).
- FIXES I APPLIED: None needed — priority/normal + kind/enhancement + status/triaged accurate.
- REMAINS: Nothing — ready for pickup as a single bounded implementation.""",
)

c(
    5060,
    f"""{HDR}
- STRENGTHS: The gap is named precisely (the OpenDesign provider reads a managed session credential the OpenCode server cannot hold; the Meta leg already complies via GET /api/credential), and the route is DECIDED: Drew's 2026-11-15 decision:v1 approved option (a) — scoped OpenCode-owned session-cookie/workspace credential with provider-only quota API, secrets via provider tooling.
- GAPS: None in the record. The blocker is implementation in the fork: the OpenCode fork server exposes no quota/usage surface and no credential shape that can hold the OpenDesign session cookie, so the ask cannot yet terminate at the server as the 2026-11-03 ruling requires.
- FIXES I APPLIED: None needed — priority/high, kind/design, status/blocked all accurate.
- REMAINS: The fork slice (server-side quota surface + session-credential shape, in the OpenCode fork) — after it lands, the OpenDesign leg repoints and this closes. No new Drew ruling needed unless the termination requirement itself is revisited.""",
)

c(
    5030,
    f"""{HDR}
- STRENGTHS: The design this issue asked for is DELIVERED: traffic classification, tunnel topology, budgets, and failure matrix — lane-reviewed and merged in PR #8399 (2026-11-11); `fleet queue verify-disposition 5030` returns merged_verified. The constraint framing (2 Gbps symmetric fiber is the scarce resource) is recorded in the body.
- GAPS: None in the design work. The issue remains open for exactly one step: final acceptance routes through Drew's review (user/review).
- FIXES I APPLIED: None needed — priority/normal was applied in today's census pass; kind/infrastructure accurate.
- REMAINS: Drew: ratify (or send back) the merged egress design. On ratification this closes; child #5203's measurement programme already proceeds against it.""",
)

c(
    5008,
    f"""{HDR}
- STRENGTHS: Correctly drawn dependency fan-in: native blocked_by edges to #1744 (phase 2, OPEN), #5006 (phase 3, OPEN), #5007 (phase 4, OPEN), with the fourth edge #5005 (phase 1) CLOSED — verified in the 2026-11-25 graph-hygiene pass and re-verified today. Scope respects the single-writer rules per component/table.
- GAPS: None. This is the last phase of epic #3142 by its own design ("the last phase to start"), so the block is ordering, not missing work.
- FIXES I APPLIED: None needed — priority/normal, kind/enhancement, status/blocked all accurate.
- REMAINS: Nothing until phases 2–4 (#1744, #5006, #5007) land; then the inspect/pause/repair surface is the pickup.""",
)

with open(os.path.join(W, "decisions.jsonl"), "a") as f:
    for d in D:
        f.write(json.dumps(d) + "\n")
print("wrote", len(D), "decisions")
