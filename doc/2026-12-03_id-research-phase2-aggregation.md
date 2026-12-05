# ID research fan-out — Phase 2 aggregation record (slice 1)

_Dated record for [#18437](https://github.com/developing-today/code/issues/18437), written 2026-12-03 by lane 1811-B-FL (claim comment 7369566852) against `main` at `ee281e0f77`. Scope of this slice, per the claim: consolidate the Phase 0 inventory and all nine Phase 1 track chapters into one structured backlog view, rebuild the dependency graph and priority order mechanically from the inventory's own fields, consolidate the tracks' candidate issues into one deduped filing list, and link the record from the book. Filing the candidate issues is the next Phase 2 slice, not this one. All counts below were computed from `pkgs/id/book/research/idea-inventory.toml` at the stated revision; nothing here was built or run beyond that read._

## Phase status

| Phase                          | State                   | Evidence                                                     |
| ------------------------------ | ----------------------- | ------------------------------------------------------------ |
| 0 — corpus mining              | Landed 2026-12-02       | Inventory + chapter `research-idea-inventory.md` (PR #18442) |
| 1 — research fan-out           | **Complete 2026-12-03** | All nine tracks landed (table below)                         |
| 2 — aggregation                | This record (slice 1)   | Filing slice still to do (list in §4)                        |
| 3 — book expansion             | Not started             | —                                                            |
| 4 — execute the priority order | Not started             | §3 is its input                                              |

## 1. The nine tracks, as landed

| Track                              | Chapter                     | PR (merged) | Inventory entries                             |
| ---------------------------------- | --------------------------- | ----------- | --------------------------------------------- |
| A — history and prior art          | `research-history.md`       | #18818      | IDEA-0476..0483 (8)                           |
| B — data / store pluralism         | `research-data.md`          | #18824      | IDEA-0492..0499 (8)                           |
| C — graph access, live query, OCAP | `research-graph-access.md`  | #18829      | IDEA-0500..0505 (6)                           |
| D — platforms and declarations     | `research-platforms.md`     | #18831      | IDEA-0524..0529 (6)                           |
| E — protocols and transports       | `research-transports.md`    | #18625      | IDEA-0454, IDEA-0458..0467 (11)               |
| F — apps and starter library       | `research-apps.md`          | #18821      | IDEA-0484..0491 (8)                           |
| G — purity and reproducibility     | `research-purity.md`        | #18749      | in IDEA-0451..0475 (9 new + the taxonomy set) |
| H — scale and hosting shapes       | `research-scale-hosting.md` | #18823      | IDEA-0516..0523 (8)                           |
| I — gap areas                      | `research-gaps.md`          | #18822      | IDEA-0506..0513 (8)                           |

The tracks landed inside ~7 hours on 2026-12-03, several in parallel, and the inventory's append-only tail absorbed three numbering collisions on the way (F vs I at 0484..0491, B vs the first Track C draft at 0492..0499, and the 0500..0507 range claimed by three drafts). Each collision was resolved by the later merger renumbering upward; no landed entry was ever renumbered. **IDEA-0514 and IDEA-0515 are the only numbers in 0001..0529 never assigned on main** — they belonged to two entries (differential projection maintenance; query budgets as capability uses) in a stood-down duplicate Track C draft (PR #18825, closed unmerged after PR #18829 landed the track). The filing slice should either re-add those two ideas under fresh numbers above IDEA-0529 or record them as deliberately dropped; the numbers 0514/0515 stay retired either way, so no reader ever sees them reused for different ideas.

## 2. The inventory, consolidated

527 entries, IDEA-0001..IDEA-0529 (two retired numbers, above). Computed breakdown at this record's revision:

| Field         | Distribution                                                                                                                                                                                      |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tier          | 1: 33 · 2: 73 · 3: 412 · 4: 9                                                                                                                                                                     |
| Kind          | proposal 196 · todo 135 · half-design 106 · idea 49 · open-question 33 · gap 8                                                                                                                    |
| Status        | recorded 422 · open-issue 82 · inferred 14 · set-aside 9                                                                                                                                          |
| Size          | S 63 · M 267 · L 174 · XL 23                                                                                                                                                                      |
| Largest areas | platform-and-language 84 · sync-and-transport 47 · store-and-data 46 · capabilities 42 · identity 41 · worlds-and-runtime 40 · authority-and-trust 35 · economy 35 · graph-and-query 28 · apps 26 |

Phase 1's contribution is 70 of the 527 (the nine tracks' ranges above, plus Track E's audit entry). The Phase 0 chapter's warning stands and is worth restating at aggregation time: area and tier were assigned by a stated heuristic at mining time, and `depends_on`/`unblocks` carry the miners' hints — the graph in §3 is the mechanical read of those fields, not a re-judgement of them.

## 3. Dependency graph and priority order, rebuilt

**Graph.** Extracting every `IDEA-####` reference inside the inventory's own `depends_on` fields yields **48 explicit entry-to-entry edges** across 527 entries. The rest of the dependency information is textual (crate names, chapter names, issue numbers) — a real finding of this aggregation: the machine-readable graph is sparse, and any Phase 4 tooling that wants to topologically walk the backlog must first enrich the edges, or work at cluster level like the Phase 0 chapter did. The most depended-on entries (in-degree from those 48 edges):

| Entry                                 | Depended on by | What it is                                                                                                |
| ------------------------------------- | -------------- | --------------------------------------------------------------------------------------------------------- |
| IDEA-0458                             | 4              | Held world sessions keyed by session ID (Track E)                                                         |
| IDEA-0468                             | 4              | Purity level as the set of input classes (Track G)                                                        |
| IDEA-0516                             | 4              | The six-cliff load-test programme (Track H)                                                               |
| IDEA-0524                             | 4              | Platform declaration artefact (Track D)                                                                   |
| IDEA-0492                             | 3              | Declared store profile per namespace (Track B)                                                            |
| IDEA-0471 / 0473 / 0477 / 0487 / 0003 | 2 each         | Purity declaration; declared fetch sources; governance capabilities; curator apps; SQL/PGQ query boundary |

**Priority order and its rule.** The order Phase 4 should work is derived, not asserted: (1) tier ascending (foundations first, per the Phase 0 assignment); (2) within a tier, entries that other entries depend on come before entries nothing depends on (in-degree descending on the §3 graph); (3) within that, smaller size first (S before M before L before XL), because a landed small foundation unblocks the same dependents sooner. The tier-1 set under this rule — the foundational queue, 33 entries — is IDEA-0001..0021 (the Phase 0 foundations: capability model, signed-record substrate, namespace contract, store planes, sync handshake, graph-query boundary, discovery URI, residency, peer/hosted equivalence) followed by the Phase 1 foundations the tracks promoted: IDEA-0472 (pinned Wasm determinism), IDEA-0492/0493 (store profiles + journal-rebuild conformance), IDEA-0500/0501 (query capabilities; cursor-resume authority recheck), IDEA-0510 (abuse controls at the grant), IDEA-0513 (world backup contract), IDEA-0516/0517/0519 (cliff-test programme; fan-out curve; blob GC safety), IDEA-0524/0525 (platform declaration artefact; three-way pre-flight). Tier 2 (73 entries) is the high-leverage band; tiers 3–4 are breadth, to be worked in area clusters as Phase 3's book chapters organise them.

## 4. Consolidated candidate-filing list (deduped)

Two tracks' candidates were already filed as real issues by the tracks themselves and are **not** in the filing list: Track E → #18618, #18619, #18620, #18621, #18622; Track G → #18744, #18745, #18746, #18747. Tracks B, C and D recorded no candidate-issues section (their inventory entries are the filing pool; the filing slice should triage their tier-1/tier-2 entries first, per §3). The remaining tracks recorded candidates explicitly "for Phase 2 filing" — consolidated here, deduped against each other and against the already-filed sets (no overlaps found):

| #   | Candidate                                                                                                                    | From | Inventory      |
| --- | ---------------------------------------------------------------------------------------------------------------------------- | ---- | -------------- |
| 1   | Lease ID namespace and directory registrations                                                                               | A    | IDEA-0476      |
| 2   | Governance capabilities for worlds (moderation/dispute/appeal as declared capability uses)                                   | A    | IDEA-0477      |
| 3   | Pre-join world facts surface (operator, ruleset, capabilities, persistence policy)                                           | A    | IDEA-0479      |
| 4   | The starter-library catalogue as a living conformance record                                                                 | F    | IDEA-0484      |
| 5   | Outward app kinds design (filing viewer; reference bridge)                                                                   | F    | IDEA-0487/0489 |
| 6   | Fantasy-console platform declarations (WASM-4, then CHIP-8)                                                                  | F    | IDEA-0491      |
| 7   | The cliff-test programme (six cliffs, load-test harness)                                                                     | H    | IDEA-0516      |
| 8   | The hosting-shape contract                                                                                                   | H    | IDEA-0520      |
| 9   | Journal-format support window in the release manifest, with refuse-silent-rollback semantics (deprecation schedule folds in) | I    | IDEA-0506      |
| 10  | Unknown-schema-version reader contract (preserve bytes, surface unresolved, retry after upgrade)                             | I    | IDEA-0507      |
| 11  | Account governance surface rendering the keyset chain                                                                        | I    | IDEA-0508      |
| 12  | World governance as a capability surface (admit/expel/succeed as chain events)                                               | I    | IDEA-0509      |
| 13  | Abuse controls at the grant (admission cost, rate, audience; report/block as chain records)                                  | I    | IDEA-0510      |
| 14  | Accessibility fixtures as a cross-shell release gate + per-app accessibility declaration                                     | I    | IDEA-0511      |
| 15  | Signed, content-addressed world/app listing records with a private-world non-disclosure rule                                 | I    | IDEA-0512      |
| 16  | World backup contract (encrypted journal archives; rehearsed restore drill as acceptance; deletion semantics)                | I    | IDEA-0513      |

Filing-slice protocol, per the track chapters' own instruction and the placeholder-ID protocol on #18437: one issue per row, the IDEA-#### ID in the body, deduped against open issues at filing time (check-before-filing), and the inventory entry updated with the IDEA → issue mapping in the same pass. Candidates 2 and 12 are near neighbours (governance as capabilities, from two tracks independently) — the filing slice should file them as one issue citing both IDEA-0477 and IDEA-0509, or state on both why they are separate; this record flags the pair rather than silently merging them.

## 5. What remains after this record

1. **Phase 2 filing slice** — the 16 rows of §4 (15 issues if the governance pair merges), plus triage of Track B/C/D tier-1/2 entries for any further filings, plus the IDEA-0514/0515 disposition (§1).
2. **Phase 3** — the Platform Development and App Development book chapters, per the tracker; the §3 priority order is their outline input.
3. **Phase 4** — work §3's order as normal fleet work, keeping inventory, graph and book live in the same pass as each landing, per the tracker's standing rule.

_Recorded by lane 1811-B-FL. The tracker #18437 stays open: Phases 2 (filing), 3 and 4 remain._
