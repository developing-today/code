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
    8546,
    f"""{HDR}
- STRENGTHS: Implementation issue with a named design of record (`doc/2026-11-11T05-24-00Z_design_id_program_eco…`, from Phase-14 step #6293) and a defined scope (program update channels + update flow into worlds, pkgs/id).
- GAPS: None structural. status/in-progress is accurate and the thread carries the working state.
- FIXES I APPLIED: None needed — priority/normal + kind/feature stand.
- REMAINS: Nothing — implementation continues per the design of record; this closes when the update channels + flow land with their tests.""",
)

c(
    6666,
    f"""{HDR}
- STRENGTHS: Acceptance is three crisp checkboxes and the thread keeps an exact criterion ledger: criterion 1 ✅ (serve-mode ShardedBackend wiring + re-discovery, PR #11216 merged 2026-11-17), criterion 2 ✅ (snapshot_id feeds the result-cache key, #5668/#9943 slices), standalone --shards path covered.
- GAPS: Criterion 3 (persistent embedded replicas for internal/public) is the sole remainder, and its gate was prose-only: it is tracked by #11213 (staged 1–4; integration shape decided in the 2026-11-23 decision record, PR #12868), but no native blocked_by edge existed.
- FIXES I APPLIED: Added a native blocked_by edge to #11213 (OPEN) so criterion 3's gate is machine-readable. status/blocked + priority/normal verified accurate.
- REMAINS: Nothing until #11213 stage 4 lands; then criterion 3 completes and this closes. Note #11213's stage 1 spike needs a laptop shard + live Turso — a host-window item on that issue, not this one.""",
    add_blocked_by=[11213],
)

c(
    6167,
    f"""{HDR}
- STRENGTHS: The umbrella body carries each queued follow-up with its evidence, and the latest live proof (lane code-h, 2026-11-27, read-only) verified the OpenClaw gateway UP on the laptop (app 2026.10.7, service running). Census lane CEN-C04 consolidated the per-section states earlier today.
- GAPS: None structural — the sections have mixed states by design (§1 activation queue was gated on #6156's HM-generation failure; the remaining sections await their live proofs), which is why this carries status/blocked as an umbrella rather than a single gate.
- FIXES I APPLIED: None needed — priority/normal + kind/enhancement stand; status/blocked was set in today's census pass and matches C04's consolidated verdict.
- REMAINS: Section-by-section live proofs on the laptop as each section's gate clears (per C04's summary above); no single pickup resolves the umbrella.""",
)

c(
    6077,
    f"""{HDR}
- STRENGTHS: The dependency structure is exemplary: native blocked_by edges to #6073, #6074, #6075 (all OPEN) were added by the 2026-11-25 graph-hygiene pass, and the body's checklist separates physical links, addressing, and switch-port configuration.
- GAPS: None. The block is physical sequencing, not missing information.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/blocked all accurate; edges verified present today.
- REMAINS: Drew's on-site pass: this interconnect follows the three Dell switch tickets (#6073–#6075, all hands items). Once the switches are racked, the cabling/IP-plan/port-config steps here are the follow-on.""",
)

c(
    6075,
    f"""{HDR}
- STRENGTHS: Drew's per-switch step list (a)–(f) is complete in the body (rails/rack, firmware with factory-config capture first, hardware verification, initial config, repo config-store at lab/switches/<hostname>, physical labels), and the hands:v1 marker names the exact owner action.
- GAPS: None. Sibling state is consistent: #6077 carries native blocked_by edges to this ticket.
- FIXES I APPLIED: None needed — priority/normal + kind/chore stand; status/blocked was aligned with its siblings in today's census pass.
- REMAINS: Drew, on-site: rack Dell switch 3 and record model, hostname, and management address here. No fleet lane can perform or verify the physical steps.""",
)

c(
    6074,
    f"""{HDR}
- STRENGTHS: Same complete per-switch step list as its siblings, the hands:v1 marker, and the #12234 audit trail (Drew's 2026-11-12 "yes this weekend hopefully" answer is recorded; no hardware facts since).
- GAPS: None in the record — the gap is purely that the physical work has not happened yet.
- FIXES I APPLIED: None needed — priority/normal, kind/chore, status/blocked all accurate.
- REMAINS: Drew, on-site: rack Dell switch 2 (steps (a)–(f)) and record model, hostname, and management address here. Blocks #6077's interconnect.""",
)

c(
    7944,
    f"""{HDR}
- STRENGTHS: The four invariants from the #5905 decision record are enumerated precisely (signed-manifest admission before routable, name-collision refusal with stable code, default_ceiling: excluded for new providers, re-admission on manifest version change, ceiling-composition audit enumeration).
- GAPS: Two label defects: no kind/* label, and the issue briefly carried two priority labels from today's census passes (priority/high added over the standing priority/normal). Slice state: slice 1's criterion is already satisfied by merged PR #10958 (DeclarationRegistry verifies the signed manifest before filing) — the remaining invariants are the open work.
- FIXES I APPLIED: Added kind/security; normalized priority to the single standing band priority/normal (removed the duplicate priority/high).
- REMAINS: Nothing — pickup-ready. Next bounded slice: the ceiling-composition audit enumeration (registry + grant ledger + journal), then the remaining admission invariants per the #5905 record.""",
    set_priority="priority/normal",
    add_labels=["kind/security"],
)

c(
    7969,
    f"""{HDR}
- STRENGTHS: Scope is pinned to the #6019 design record (PR #7968) section by section — sweep runner (§6 locking/drain, §2 usefulness filter with closed reason-code set), landing rules (content-addressed staging; the runner never promotes and never deletes; promotion stays with the #6057 gate), guardrail monitor (§4), reporting (§5).
- GAPS: None in the spec. State: an implementation exists as PR #12301 and queue task 20732 is bound to it as pr-bound-shepherd (review CI, merge when green, do NOT re-implement) — that binding is the pickup route, recorded here so no lane re-implements from scratch.
- FIXES I APPLIED: None needed — priority/normal + kind/feature stand; status/parked + queue/parked correctly reflect the shepherd park (a stale status/needs-triage was already removed in today's census pass).
- REMAINS: Shepherd PR #12301 to merge. The body's gates still bind after merge — notably the secret-tier hold until #6059 lands, so no production schedule is enabled by the merge alone.""",
)

c(
    8043,
    f"""{HDR}
- STRENGTHS: The body is a model incident-cleanup record: the fabricated-result mechanism, the healthy-service evidence (all 6 targets verified on real Globalping output), and the same-day correction in the daily log are all cited.
- GAPS: Criteria 1–2 stand verified by repeated firsthand read-only checks (latest 2026-11-28T04:28Z): the three false incidents remain closed/absent on /alerts. The sole remainder is criterion 3's evidence — a fresh scheduled Globalping watch run reporting all 6 targets healthy with no new incident. Label defect found: the issue briefly carried two priority labels from today's census passes.
- FIXES I APPLIED: Added kind/chore; normalized priority to the single standing band priority/low (removed the duplicate priority/normal).
- REMAINS: One scheduled Globalping watch run with all-healthy output — an evidence gate, no code work and no Drew decision. This closes when that run is recorded here.""",
    set_priority="priority/low",
    add_labels=["kind/chore"],
)

c(
    8052,
    f"""{HDR}
- STRENGTHS: The body is the complete dispatch brief for the Scheduled Suggestions run (survey scope, verification bar, filing rules), so the run vehicle is self-describing.
- GAPS: None for its purpose. Two independent triage verdicts (2026-11-26) concur: this is the pm-dispatch-owned Scheduled Suggestions run vehicle, not a queue-lane acceptance task, and no new substantive work product has landed since the 2026-11-24 second-pass note.
- FIXES I APPLIED: Added kind/chore (run vehicle / housekeeping); priority/low was applied in today's census pass and stands.
- REMAINS: Nothing for lanes — leave open for the dispatch owner's scheduled runs.""",
    add_labels=["kind/chore"],
)

c(
    8102,
    f"""{HDR}
- STRENGTHS: A complete dated audit: Drew's rule ("all the providers renew themselves", 2026-11-09) stated up front, the three same-night defect instances that motivated it, and every door checked against the rule with the live-config method recorded.
- GAPS: Label defects: no kind/* label, and the issue briefly carried two priority labels from today's census passes (priority/high over the standing priority/low — a parked audit record is not high priority). The audit's own remainder is a dated re-check: the park extends past the 2026-12-03 gate recorded in the thread.
- FIXES I APPLIED: Added kind/security (credential/token-renewal surface); normalized priority to priority/low (removed the duplicate priority/high).
- REMAINS: The dated acceptance re-check after 2026-12-03 — verify each provider still self-renews and record it here. No Drew decision needed.""",
    set_priority="priority/low",
    add_labels=["kind/security"],
)

c(
    5765,
    f"""{HDR}
- STRENGTHS: Tracking epic with an accurate, verifiable checklist (rechecked 2026-11-27): closed children #5766, #5768 (M1), #5769 (M2), #5770 (M3), #5771; the design of record is PR #5764.
- GAPS: It carried no kind/* label despite being a pure tracker. Open remainder, each with its own route: #5767 (Cloudflare target class — blocked, close-out demo outstanding), #5772 (VM guests — parked, host-proof remainder), #15827 (M4: pm-stack off the checkout — open, first slices in flight).
- FIXES I APPLIED: Added kind/tracker.
- REMAINS: Nothing at the epic level — it closes when #5767, #5772, and #15827 land.""",
    add_labels=["kind/tracker"],
)

c(
    5772,
    f"""{HDR}
- STRENGTHS: The current-state inventory is exact (libvirtd enabled, zero guest definitions, the one microvm.nix `prometheus` seed and the flake's make-vm-configurations machinery), and the first deliverable already landed: PR #9186 (renderer decision, guest registry + mutable carve-out list with waiver rule, `deploy vm:` spec). Dependency #10083 is CLOSED.
- GAPS: It carried no kind/* label. The sole remaining acceptance is not a repo slice: the live AMD-host lifecycle proof in `doc/2026-11-12_vm-guests-generation-discipline…`.
- FIXES I APPLIED: Added kind/infrastructure. priority/normal + status/parked stand.
- REMAINS: A dedicated quiesced AMD host window to run the lifecycle proof (create/start/stop/destroy a declarative guest end-to-end) and record it here. Host scheduling is Drew's call.""",
    add_labels=["kind/infrastructure"],
)

c(
    5773,
    f"""{HDR}
- STRENGTHS: The design commitments are precise (two independently toggleable front-end stages in pipeline order, classical spell-correction mechanism with Damerau–Levenshtein + trigram candidates, planner/rewriter with provenance), and the gate ledger is maintained in the thread.
- GAPS: None now. Original gates were #5774 + #5668 + #5733: #5668 CLEARED (closed 2026-11-17) and #5733 CLEARED (closed); the sole remaining blocker is #5774 (the query-time parameter surface where Stage 2's toggles live), and a native blocked_by edge to #5774 is recorded.
- FIXES I APPLIED: None needed — priority/normal, kind/feature, status/blocked all accurate; edge verified present.
- REMAINS: Nothing — this unblocks the moment #5774 lands; pickup then follows the body's stage plan.""",
)

c(
    5690,
    f"""{HDR}
- STRENGTHS: Design scope is fully discharged with receipts: agent.events sink (PR #6762) and quota_records sink (PR #6655) MERGED, the nine-point design (PR #14109) merged 2026-11-24, and `doc/fleet/agent-events-turso.md` on main. The body's placement argument (§9: append-only ledgers are Turso staging natives) is evidence-backed with live row counts.
- GAPS: None in the record. Sole remainder is Step 4: Postgres decommission of the two source tables.
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/blocked all accurate for the gated remainder.
- REMAINS: Drew-gated: the Step 4 PG decommission needs a green PG window / Drew's go per the design doc. After the decommission is verified, this closes; the wave tracker is #6581.""",
)

c(
    5692,
    f"""{HDR}
- STRENGTHS: Design scope discharged (PRs #5667, #5689, #13930 merged) and wave-1 shadow copy completed with exact parity (97,178 rows, 2026-11-06) — the migration evidence is stronger than most.
- GAPS: The execution gate was prose-only: the consumer cutover (ingest/view repoint) is owned by umbrella #6581, and four shared staging tables also touch #5695's D1 tail — but no native blocked_by edge existed.
- FIXES I APPLIED: Added a native blocked_by edge to #6581 (OPEN, status:in-review) so the cutover gate is machine-readable. priority/normal + kind/design + status/blocked stand.
- REMAINS: The #6581 consumer cutover; then the curated-rows move completes and this closes. Nothing else is missing for pickup.""",
    add_blocked_by=[6581],
)

c(
    5693,
    f"""{HDR}
- STRENGTHS: The migration itself is complete with receipts: cutover landed (PR #10047), design/closeout PR #13923 merged, and the retention math is explicit (last Postgres ci.events write 2026-11-06T18:00:26Z; 90-day boundary 2027-02-04 — verified not yet met, 2026-11-29).
- GAPS: None. Sole remainder: dropping the read-only Postgres `ci.events` archive.
- FIXES I APPLIED: None needed — priority/low, kind/design, status/parked all accurate for a date-gated remainder.
- REMAINS: Two gates, both recorded: (1) the 2027-02-04 retention boundary must pass; (2) Drew's drop decision after it. Calendar + Drew item — no lane action before then.""",
)

c(
    5670,
    f"""{HDR}
- STRENGTHS: Drew's §8 order is itemized as a live-items → destinations table (atlas_search.py → pkgs/atlas-search as the permanent Python reference, eval3.py + golden-311 → eval tooling, embed scripts → aggregator stages, wrapper retirement condition), and Phase 1 is complete (PR #14133).
- GAPS: Label defects: no kind/* label, and the issue briefly carried two priority labels from today's census passes (priority/normal added over the standing priority/medium). Child state (per today's census pass): #14128 OPEN (atlas-ingest adapter gap → #14162), #14129 OPEN (atlas-backup → `fleet search backup`; PR #16813 in flight, closes after one nightly cycle on the verb), #14131 OPEN/parked.
- FIXES I APPLIED: Added kind/infrastructure; normalized priority to the single standing band priority/medium (removed the duplicate priority/normal).
- REMAINS: Nothing at the tracker level — pickup continues on #14128/#14129/#14131; the tracker closes when the outside copies are retired.""",
    set_priority="priority/medium",
    add_labels=["kind/infrastructure"],
)

c(
    5674,
    f"""{HDR}
- STRENGTHS: A properly decomposed design parent: parent protocol #2036 is CLOSED, child decision records #5808/#5809/#5810 are CLOSED, and the problem statement (canonical postcard wire schema + adapter family for non-UDP carriers) is precise about what it does not replace.
- GAPS: None. Follow-on design tickets (1, 2, 3–8 per the triage record) carry the implementation path; no code fix belongs on this issue itself.
- FIXES I APPLIED: None needed — priority/normal, kind/design, status/triaged all accurate.
- REMAINS: Nothing — this design parent follows its follow-on tickets; pickup belongs there.""",
)

c(
    5695,
    f"""{HDR}
- STRENGTHS: Complete and honest design record, including the counter-argument against its own move (54 rows may not justify a third platform) and the §9.4 Q2 gate stated up front.
- GAPS: None remaining in the record. Gate history: §9.4 Q2 was ANSWERED (Drew, 2026-11-06), the D1 pilot EXECUTED and completed 54/54 rows verified (2026-11-07, loaded from the backup dump — no PG window needed), and the cutover design landed in PR #14113.
- FIXES I APPLIED: None needed — priority/normal was applied in today's census pass and stands; kind/design + status/triaged accurate.
- REMAINS: The cutover tail rides the #5692-headed migrations (see #6581 wave state) — no separate pickup on this issue. It stays open as the design home until the wave lands.""",
)

c(
    5696,
    f"""{HDR}
- STRENGTHS: The body IS the complete decision record (9,384 chars): verified topology, the actual proxy path, and a reasoned verdict per eBPF use — data-path acceleration rejected for the current topology, observability deferred with named triggers T1–T4.
- GAPS: None. Repeated triage (latest 2026-11-26) concurs: already settled, no follow-on packet.
- FIXES I APPLIED: None needed — priority/low was applied in today's census pass and stands; kind/design + status/triaged accurate.
- REMAINS: Nothing until one of triggers T1–T4 fires; then the observability half re-opens as its own implementation issue.""",
)

c(
    5783,
    f"""{HDR}
- STRENGTHS: The homelessness argument is well-evidenced: #2343 (bridge) and #5686 (provider model) each scope the ESP32 platform questions OUT in their own words, and this issue owns exactly that gap (boards, provisioning, firmware lifecycle/OTA, power, field failure modes). The decision record is merged (PR #8001) and every input relation is settled (#2343, #5686, #5684, #5671 all CLOSED).
- GAPS: The design cannot finish on settled inputs alone: the board/provisioning/OTA/power choices themselves are unsettled design decisions (per census lane CEN-C04's verdict today), and they are not enumerated as a pick-list anywhere on the issue.
- FIXES I APPLIED: None needed — priority/low, kind/design, status/triaged all accurate.
- REMAINS: Drew/design decisions on the platform choices (reference board posture, provisioning route, OTA/signing scheme, power behaviour) — once picked, the design completes from the merged record's skeleton. Flagged for Drew's decision list.""",
)

c(
    5774,
    f"""{HDR}
- STRENGTHS: The principle is stated as a testable rule (anything not baked into storage is settable per query, identical names in CLI flags and the raw query format), with a v1 knob inventory (per-shard/global top-k, signal weights + multipliers, Jaccard depth/threshold, RRF k, stage toggles, hint override).
- GAPS: State correction for pickers: the query-time parameter contract v1 has LANDED (PR #8259 merged 2026-11-10 — versioned defaults shared by CLI, raw SearchRequest and atlas-core; independent shard/global top-k; configurable RRF k and weights). What remains is not the contract but the evidence half: benchmark-derived defaults per the issue's purpose (values benchmarked without editing code), which is why the standing verdict is "blocked on evidence, not code" (CEN-C04, today). This issue also gates #5773 via a native blocked_by edge.
- FIXES I APPLIED: None needed — priority/normal + kind/feature stand.
- REMAINS: The benchmark/evidence pass over the landed knob surface to set proven defaults; then #5773 unblocks and this can close.""",
)

c(
    5534,
    f"""{HDR}
- STRENGTHS: The design governs explicitly (design #2036, `doc/2026-11-01_design_id2036.md`), scope is bounded (pkgs/id + tests), and the current state is honestly recorded: messaging/envelope layer landed; the v1 relay protocol as specified is not fully landed. Labels were completed in today's census pass (app/id + kind/enhancement; priority/high + status/in-review stand).
- GAPS: The unlanded relay remainder is not sliced anywhere — there is no bounded sub-issue a lane can claim against the design's relay sections, which is why this keeps drawing triage instead of implementation.
- FIXES I APPLIED: None needed after today's label completion; this comment records the slicing gap as the pickup blocker.
- REMAINS: Next step for whoever picks this up: cut the relay remainder into one bounded slice against the #2036 design doc (name the protocol sections it covers), implement it in pkgs/id with tests naming the design as oracle, and record the slice here. No Drew decision needed.""",
)

c(
    5523,
    f"""{HDR}
- STRENGTHS: Design provenance is complete (#2283, `doc/2026-11-01_design_id2283.md`) and the scope boundary (pkgs/id + tests) is clear.
- GAPS: The body's premise is stale and I am correcting it here: it claims "zero implementation / no jurisdiction logic anywhere in pkgs/id", but the hosted data-plane scaffold for #5199 merged in PR #5286 already implements a large part of design #2283 in `pkgs/id/hosted-worker` — `src/routing.ts` with fail-closed `parseJurisdiction` and per-user store scoping (scoping findings 2026-11-04, re-validated 2026-11-14). A cold picker would re-build what exists.
- FIXES I APPLIED: None to labels (priority/normal + kind/enhancement accurate). This comment supplies the corrected current-state summary.
- REMAINS: The umbrella remainder = the parts of #2283 the #5199 scaffold does not cover; next step is a gap pass diffing the design doc against pkgs/id/hosted-worker and filing the delta as bounded slices.""",
)

c(
    5451,
    f"""{HDR}
- STRENGTHS: Acceptance is complete and testable: scheduled dry-run key-set diff against the committed mirror, drift surfaced as an app-filed issue with key NAMES only (never values), demonstrated once against a stale mirror and once against a fresh one.
- GAPS: The blocker is operational, and I am recording it plainly because an earlier note today said "blocker: none found": the freshness workflow is gated (no BWS_FRESHNESS_ENABLED variable) and the repo has NO registered Actions runners (total_count=0, re-verified 2026-11-26 and 2026-11-28) — per the 2026-11-22 runner decision, no new runner and no flag change until an existing fleet-host runner holding Bitwarden access registers.
- FIXES I APPLIED: None needed — priority/normal stands; the labels correctly show the parked state.
- REMAINS: Infra decision: register a credentialed fleet-host runner (or revisit the flag/runner decision) — then the workflow enables and the two demonstrations in the acceptance can run. Flagged for Drew's list as an infra call.""",
)

c(
    5350,
    f"""{HDR}
- STRENGTHS: Programme epic with an approved design of record (PR #5348), headline decisions in the body, and Gates A/B/C defined. All six step issues #5351–#5356 are CLOSED (re-verified today by two lanes).
- GAPS: None in the record. The epic's only open gate is Gate C (the index-backend default), explicitly deferred pending paired A/B evidence.
- FIXES I APPLIED: None needed — priority/high + kind/enhancement stand for Drew's ruled programme.
- REMAINS: Drew-side: the Gate C A/B evidence lives in dezren39/hatch-personal#20 (OPEN, last updated 2026-11-12). When that evidence lands, Gate C is decided and the cutover remainder proceeds; no lane-executable slice remains on this epic until then.""",
)

c(
    5447,
    f"""{HDR}
- STRENGTHS: The body is a complete removal brief: why the override exists (nixpkgs Haskell builder dropped pkg-config from build environments at the channel rev; the Cabal-7620 failure is quoted), where it lives (`nixos/environment/default.nix`, the nixpkgs-25 overlay extending haskellPackages.regex-pcre), and Drew's 2026-11-04 ruling that created it.
- GAPS: It carried no kind/* label. The wait condition is external: stock haskellPackages.regex-pcre must build at the channel rev without the override.
- FIXES I APPLIED: Added kind/chore. priority/low + status/parked + status/waiting-dependency accurately reflect the upstream wait.
- REMAINS: Pickup when the channel rev updates: test-build stock regex-pcre; if it builds, delete the overlay override, rebuild the amd closure, and close this. No Drew decision needed.""",
    add_labels=["kind/chore"],
)

c(
    5528,
    f"""{HDR}
- STRENGTHS: Implementation issue with a named design (#3397 — jurisdiction-partitioned hosted worlds and world blobs) and an accurate status/in-progress; sibling #5523's census note today records the shared scaffold state in pkgs/id/hosted-worker.
- GAPS: None structural found on recheck; progress is tracked in the thread against the design.
- FIXES I APPLIED: None needed — priority/normal + kind/infrastructure stand.
- REMAINS: Nothing — implementation continues per design #3397; closes when the partitioned worlds + blob paths land with tests.""",
)

c(
    6254,
    f"""{HDR}
- STRENGTHS: A properly quantified pool flag: AA Intelligence Index 34.6 vs the seated Flash-class rungs, catalog pricing, and throughput — the trade is stated in numbers, not vibes, and the hypothesis is routed through the #1342 controlled-test mechanism as designed.
- GAPS: None now. The gate was prose-only until the 2026-11-25 graph-hygiene pass; the native blocked_by edge to #1342 (OPEN) is verified present today, and the gate was re-verified 2026-11-28 (task 12499: #1342's controlled A/B acceptance is still incomplete).
- FIXES I APPLIED: None needed — priority/low was applied in today's census pass and fits a speculative pool candidate; kind/feature + status/blocked accurate.
- REMAINS: The #1342 controlled A/B (Hy4 vs Flash #high on real task batches, after a fresh opencode-go quota read). This flag lands or dies on that evidence — no Drew decision needed.""",
)

with open(os.path.join(W, "decisions.jsonl"), "a") as f:
    for d in D:
        f.write(json.dumps(d) + "\n")
print("wrote", len(D), "decisions")
