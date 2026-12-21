# The ID idea inventory: every recorded idea, its dependencies, and the priority order

For the December 12 sequence, use the [ordered pickup list](ordered-pickup.md). The December 11 [inventory reconciliation](https://github.com/developing-today/code/issues/20788#issuecomment-7636841253) counted 675 entries. Check the [Drive comparison](ordered-pickup.md#reconcile-source-before-pickup) before attaching an issue to an idea. A filing may name one idea and describe another. Earlier counts below refer to their dated passes.

_Phase 0 (2026-12-02) + Phase 1 Tracks A–I (2026-12-02) + Phase 2 Aggregation (2026-12-03) + Phase 4 Foundational Slices & Reflection Pass 1 (2026-12-06) + Phase 4 Pass 2 (2026-12-08) of the ID research fan-out under [#18437](https://github.com/developing-today/code/issues/18437). The commissioning prompt is the dated record [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). The machine-readable backlog is [`idea-inventory.toml`](idea-inventory.toml) in this directory; the full Phase 2 aggregation record and placeholder-ID issue manifest live in [`doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md) and [`candidate-issues.toml`](https://github.com/developing-today/code/blob/main/doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/candidate-issues.toml); the Phase 4 standing reflection memo lives in [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md) and `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md`._

_Phase 4 Pass 2 update, 2026-12-08: after Phase 4 Pass 1 landed five foundational Rust contract and `redb` store slices (`11` `partially-landed`, `652` canonical entries, `516` symmetric edges), Phase 4 Pass 2 landed paired-world query/navigation/capability non-interference (`IDEA-0571`), `id-caps` Pass 1 follow-through contracts (`IDEA-0615` ceiling-audit/used-caps purity findings, `IDEA-0583` BLAKE3 `SessionCapabilityAgreement` & remediation, `IDEA-0651` silent-narrowing diff/approval policy, `IDEA-0652` epoch parity-drift detector, `IDEA-0653` multi-slot purity regression gate), and `IDEA-0558` weak-key admission filtering + multi-scalar batch Ed25519 verification in `id-core` and `id-store`, bringing `partially-landed` to **17** across the unchanged **652 canonical entries** and **516 symmetric edges**. Upstream's own Phase 2 aggregation record is `doc/2026-12-03_id-research-phase2-aggregation.md`._

## What this is

The ID programme has been designing in public across dated design records, book chapters, code comments, open issues, and nine Phase 1 research tracks. This inventory unifies all of them into one stable, machine-verifiable backlog with an acyclic dependency graph and a deterministic priority order. It expands this research section's living records (the theme chapters, [Route each open issue to its next proof](roadmap-routing.md), [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md), and the [Current ID issue map](current-issue-map.md)) without replacing them; where a theme chapter or dated research record carries fuller detail than a one-line inventory statement, the fuller record wins.

**December 8 historical snapshot — 652 canonical entries through `IDEA-0656`.**

- **Phase 0 baseline (`IDEA-0001..IDEA-0457`, 457 entries):** mined 2026-12-02 from six corpus shards (512 candidates merged across shards) plus the 16-entry gap pass (`IDEA-0442..IDEA-0457`). Zero IDs were renumbered or deleted; upstream statement updates (`IDEA-0168` from `#18448` and `IDEA-0195` from `#18521`) are preserved verbatim.
- **Upstream Track E (`IDEA-0458..IDEA-0467`, 10 entries):** from upstream PR `#18625` (`pkgs/id/book/research/research-transports.md`, issues `#18618`–`#18622`; `#18618` `PR #18680`, `#18620` `PR #18688`, `#18621` `PR #18667`, and `#18622` `PR #18700` have since landed on `main`, leaving `#18619` live `OPEN`). Three overlapping Track E provisional entries (`IDEA-TE-01`, `IDEA-TE-07`, `IDEA-TE-12`) map directly into `IDEA-0458`, `IDEA-0467`, and `IDEA-0466`.
- **Upstream Phase 2 slice 1 (`IDEA-0468..IDEA-0541`, 70 entries, upstream numbering kept):** one row per idea of upstream's aggregation record. Live-GitHub observations about closed upstream issues remain recorded as *proposed, not applied* in the Phase 2 aggregation record §4.3; only rows with newly landed Phase 4 contract code on this branch (`IDEA-0529`, `IDEA-0533`, `IDEA-0534`, `IDEA-0539`) were promoted to `partially-landed` with their landed module paths appended to `sources`.
- **Phase 1–2 additions (`IDEA-0542..IDEA-0650`, 109 entries):** all 132 provisional Phase 1 `[[idea]]` entries across Tracks A–I are accounted for with zero dropped items (`101` standalone `canonical_new` + `16` merged into unified cross-track entries + `3` absorbed into Phase 0 `IDEA-0185`/`0453`/`0456` + `3` absorbed into Track E `IDEA-0458`/`0466`/`0467` + `9` whose canonical entry was merged into an upstream Phase 2 row).
- **Phase 4 reflection follow-ups (`IDEA-0651..IDEA-0656`, 6 entries):** surfaced by [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md) and `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md` after landing the Phase 4 `id-caps`, `id-core`, and `id-store` contract slices (`#18437`), recorded under the Placeholder-ID protocol (no live GitHub issue creation).
- **Tier breakdown:** Tier 1 Foundations = **39**; Tier 2 Programmes = **128**; Tier 3 Items = **476**; Tier 4 Set-Asides = **9** (`39 + 128 + 476 + 9 = 652`; all `643` non-set-aside entries remain actionable, `0` fully `landed`, `17` `partially-landed`).
- **Status breakdown:** `recorded` = **512**, `open-issue` = **105**, `partially-landed` = **17** (`IDEA-0446`, `0447`, `0449`, `0450`, `0451`, `0452`, `0529`, `0533`, `0534`, `0539`, `0558`, `0571`, `0583`, `0615`, `0651`, `0652`, `0653`), `inferred` = **9**, `set-aside` = **9**, `landed` = **0** (`512 + 105 + 17 + 9 + 9 + 0 = 652`).

## December pickup and canonical inventory

The [current issue map](current-issue-map.md) carries the operational pickup order and gates. Foundational research rank below measures dependency leverage. The inventory now covers **660 ideas and 531 directed edges**.

| Snapshot | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Recorded | Open-issue | Partially landed | Inferred | Set aside | Landed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| December 10 pickup census | 39 | 128 | 484 | 9 | 446 | 179 | 17 | 9 | 9 | 0 |
| App acceptance update | 39 | 128 | 484 | 9 | 446 | 178 | 18 | 9 | 9 | 0 |
| December 11 MCP presence removal (#22376) | 39 | 128 | 484 | 9 | 435 | 183 | 18 | 9 | 9 | 6 |
| December 11 app and platform reconciliation | 39 | 128 | 499 | 9 | 160 | 460 | 28 | 9 | 9 | 9 |
| Phase 4 Pass 4 merge-up (2026-12-18) | 39 | 131 | 501 | 9 | 157 | 415 | 58 | 8 | 10 | 32 |

IDEA-0318 is landed by [PR #22454](https://github.com/developing-today/code/pull/22454):
`presence.set` is removed from the pinned v1 surface instead of adding a protocol
frame. Presence remains connection-scoped through join/leave; the removed name
returns `UnknownTool`. The former question stays in the inventory statement as
history, with the exact-surface regression test recorded in `sources`.

| ID | Filed work | Canonical prerequisites |
| --- | --- | --- |
| IDEA-0657 | [#21847 Godot presenter for Sketch on desktop and web](https://github.com/developing-today/code/issues/21847) | IDEA-0539, IDEA-0578 |
| IDEA-0658 | [#21848 Phaser scene lifecycle and input parity for Sketch](https://github.com/developing-today/code/issues/21848) | IDEA-0539, IDEA-0578 |
| IDEA-0659 | [#21849 Unity and Unreal export qualification for ID worlds](https://github.com/developing-today/code/issues/21849) | IDEA-0539, IDEA-0578 |
| IDEA-0660 | [#21844 Optional gyroscope navigation across Android and web](https://github.com/developing-today/code/issues/21844) | IDEA-0004, IDEA-0447 |
| IDEA-0661 | [#21845 NDEF label to reader-authorized object preview](https://github.com/developing-today/code/issues/21845) | IDEA-0004, IDEA-0019 |
| IDEA-0662 | [#21846 Cross-shell pinch zoom as a graph viewport action](https://github.com/developing-today/code/issues/21846) | IDEA-0263 |
| IDEA-0663 | [#21851 Find a past note through Atlas and reopen the permitted source](https://github.com/developing-today/code/issues/21851) · [#21887 User-owned notebook and session grants](https://github.com/developing-today/code/issues/21887) | IDEA-0093, IDEA-0302, IDEA-0646 |
| IDEA-0667 | [#21850 Manifest-derived ID app roster and per-surface evidence](https://github.com/developing-today/code/issues/21850) | IDEA-0452 |
| IDEA-0668 | [#22574 Meeting planner across time zones](https://github.com/developing-today/code/issues/22574) | — |
| IDEA-0669 | [#22572 Study decks with private review history](https://github.com/developing-today/code/issues/22572) | IDEA-0452 |
| IDEA-0670 | [#22586 Exact quotation from a permitted source](https://github.com/developing-today/code/issues/22586) | IDEA-0663 |
| IDEA-0671 | [#22588 Shared equipment loans](https://github.com/developing-today/code/issues/22588) | IDEA-0369 |
| IDEA-0672 | [#22589 Offline field forms](https://github.com/developing-today/code/issues/22589) | IDEA-0369 |
| IDEA-0673 | [#22590 Portable reading shelf](https://github.com/developing-today/code/issues/22590) | IDEA-0670 |
| IDEA-0674 | [#22591 Reversible paperwork inbox](https://github.com/developing-today/code/issues/22591) | IDEA-0118, IDEA-0663 |
| IDEA-0675 | [#22592 Offline departure cards](https://github.com/developing-today/code/issues/22592) | IDEA-0369 |
| IDEA-0676 | [#22593 Task continuity across adaptive windows](https://github.com/developing-today/code/issues/22593) | IDEA-0267 |
| IDEA-0677 | [#22594 Shared TV projection with private companion](https://github.com/developing-today/code/issues/22594) | IDEA-0267 |
| IDEA-0678 | [#22595 Reversible typed app handoff](https://github.com/developing-today/code/issues/22595) | IDEA-0004 |
| IDEA-0679 | [#22577 Switch and refreshable braille task proof](https://github.com/developing-today/code/issues/22577) | IDEA-0532 |
| IDEA-0680 | [#22596 Checklist glance on watch surfaces](https://github.com/developing-today/code/issues/22596) | IDEA-0267 |
| IDEA-0681 | [#22585 Significant properties of migrated originals](https://github.com/developing-today/code/issues/22585) | IDEA-0118 |
| IDEA-0682 | [#22587 Offline app recovery kit](https://github.com/developing-today/code/issues/22587) | IDEA-0633, IDEA-0681 |
| IDEA-0683 | Pass 4 reflection follow-up: Browser pre-flight Parity Card UX, standalone `id world preflight`, and `notes-wall` inline `app.toml` cutover | IDEA-0536, IDEA-0579, IDEA-0651, IDEA-0652, IDEA-0653 |
| IDEA-0684 | Pass 4 reflection follow-up: Live `WorldHub` `LeaseMap` renewal loops, `LeasePolicyTable` admission, and `DrfScheduler` `QuotaCap` runtime wiring | IDEA-0542, IDEA-0639 |
| IDEA-0685 | Pass 4 reflection follow-up: Autonomous blob re-encryption, residency migration, and partition-aware GC operational scheduler | IDEA-0519, IDEA-0654 |
| IDEA-0686 | Pass 4 reflection follow-up: Network-synced witness-handover gossip, fork-resolution propagation, and guided TUI/Web fork-recovery UX | IDEA-0655, IDEA-0656 |
| IDEA-0687 | Pass 4 reflection follow-up: Offline multi-year archive verifier unifying `PrefixPruneTombstone`, `BlobLineageKind::Succeeds` chains, and `IDBUNDLE/2` | IDEA-0647, IDEA-0654, IDEA-0655 |

The [December filing census](https://github.com/developing-today/code/blob/e6c718f44ec85883a13cffd8861a7a1954826aba/doc/2026-12-11_id-pickup-review/phase2-filings.json) maps 47 earlier issues to 69 distinct ideas. All 69 issue numbers are now attached to their canonical rows. Among the 42 open filings, 62 recorded ideas moved to `open-issue` and two retained their `partially-landed` classification. Five closed filings retain their recorded status until code or acceptance evidence establishes what landed. Four existing ideas also gained current pickup issues for [bounded offline working sets #21852](https://github.com/developing-today/code/issues/21852), [measured ECS performance classes #21853](https://github.com/developing-today/code/issues/21853), [invitation-based friend hosting #21855](https://github.com/developing-today/code/issues/21855), and [portable checklist localization #21857](https://github.com/developing-today/code/issues/21857). The census records historical status and issue fields at its basis commit.

The [complete research order](evidence/idea-priority-2026-12-11.json) joins the 21:59 UTC census with the inventory. The reconciliation matched 283 issue titles ending in an explicit idea ID, preserved partial and completed work, and added fifteen proposals and outcomes from [ID through 2031](five-year-roadmap.md). Check [operational pickup](ordered-pickup.md) separately for ownership and dependencies.

The [BagIt wrapper](https://github.com/developing-today/code/pull/22578) and [Meeting Planner](https://github.com/developing-today/code/pull/22579) have landed. The NFC decoder still needs a physical reader and preview. The host matrix now distinguishes historical receipts from unverified surfaces. Continued receipt coverage belongs to the starter library.

## The dependency graph

All **680** canonical entries participate in one machine-checked directed acyclic graph (**565** symmetric directed edges encoded as canonical `IDEA-####` tokens in `depends_on` and `unblocks`, `0` cycles, `0` self-loops, `0` dangling IDs, `100%` bidirectional `depends_on <-> unblocks` symmetry, `9` fully `landed` rows in this update, `0` `landed -> actionable` violations, and `0` new Tier 1 prerequisites pointing to Tier > 1; the `4` upstream-owned Tier 1 -> Tier > 1 edges (`IDEA-0510`->`IDEA-0509`, `IDEA-0513`->`IDEA-0506`, `IDEA-0533`->`IDEA-0471`, `IDEA-0533`->`IDEA-0473`) are kept verbatim). Upstream's own edges are kept as written; where upstream recorded only one direction of an edge, the missing reciprocal token was added.

Read at cluster level (a conceptual reading of the themes; not every arrow below is an encoded `IDEA-####` edge, because upstream rows keep upstream's free-text prerequisites), the Phase 2 dependency direction unifies Phase 0's substrate with the Phase 1 contract layers:

```text
planes model (0012) ──► signed-record substrate (0017) ──► receipt contract (0016) ──► reconstruction-as-admission (0006)
      │                          │                                                               │
      │                          ▼                                                               ▼
      │               store ports (0014) ──► admission pipeline (0007) ──► GraphIndex (0568)   capability model (0001)
      │                     │                      │                          │                  │          │
      │                     ▼                      ▼                          ▼                  ▼          ▼
      │          blobs (0450) + journals (0449)  IndexedDB (0011)   GraphQueryIR (0566)   providers (0004)  CapExpr (0446)
      │                     │                                          │          │              │          │        │
      ▼                     ▼                                          ▼          ▼              ▼          ▼        ▼
 namespace (0009) ◄── sync (0013) ──► writer sets (0005→0008)    Falcor (0015) NI-1 (0571)  purity (0451) preflight (0447)
      │                     │                  │                       │                          │             │
      ▼                     ▼                  ▼                       ▼                          ▼             ▼
 leasing (0542)    IdCapChain/Willow (0572)  knowledge (0018)   GraphSub/IVM (0505→0567)   StrictV1 (0616) semantic/2 (0577→0578)
      │                     │                  │                       │                          │             │
      ▼                     ▼                  ▼                       ▼                          ▼             ▼
 namespaces/petnames  held carriers (0458)   apps on one graph   starter conformance (0452)  PooledHub (0627) Kitty/ECS (0448/0457)
      │                                        │                                                  │
      └────────────────► residency (0020) ──► peer/hosted equivalence (0021) ──► 4-shape hosting, backup & 5-year archive
```

The load-bearing chains, with their canonical IDs:

- **Authority & capability-contract chain:** [IDEA-0012](idea-inventory.toml) (independent planes) -> [IDEA-0017](idea-inventory.toml) (signed-record substrate `#9106`) -> [IDEA-0016](idea-inventory.toml) (one receipt contract) -> [IDEA-0006](idea-inventory.toml) (reconstruction is admission) -> [IDEA-0001](idea-inventory.toml) (requested vs discovered-used capabilities) -> [IDEA-0004](idea-inventory.toml) (provider registry) -> [IDEA-0446](idea-inventory.toml) (`id-cap-expr/1` requirement expressions) -> [IDEA-0451](idea-inventory.toml) (6-level declared purity taxonomy) and [IDEA-0447](idea-inventory.toml) (platform specialization declarations and client pre-flight).
- **Storage, blob & journal chain:** [IDEA-0014](idea-inventory.toml) (separate store ports) -> [IDEA-0007](idea-inventory.toml) (`#10192` lifecycle hooks & admission pipeline) -> [IDEA-0011](idea-inventory.toml) (IndexedDB request-batch profile) and [IDEA-0568](idea-inventory.toml) (`GraphIndex` secondary covering indexes & retractions); in parallel [IDEA-0450](idea-inventory.toml) (`id.blob/v1` hash metadata & lineage) -> [IDEA-0449](idea-inventory.toml) (`id.journal/v1` forgery-resistant linked-list journals) -> [IDEA-0558](idea-inventory.toml) (weak-key-guarded Ed25519 batch verification & checkpoints).
- **Graph query, OCAP & sync chain:** [IDEA-0013](idea-inventory.toml) (`/id-sync/1`) -> [IDEA-0005](idea-inventory.toml) -> [IDEA-0008](idea-inventory.toml) (writer sets v2) and [IDEA-0572](idea-inventory.toml) (`IdCapChain v2` + `id-willow/v1`); [IDEA-0003](idea-inventory.toml) + [IDEA-0568](idea-inventory.toml) -> [IDEA-0566](idea-inventory.toml) (`GraphQueryIR` on `GraphIndex` + `KeysetCursorV2`) -> [IDEA-0015](idea-inventory.toml) (Falcor path-sets `#7612`) and [IDEA-0571](idea-inventory.toml) (paired-world NI-1 non-interference).
- **Addressing, leasing & runtime chain:** [IDEA-0019](idea-inventory.toml) (`id://` URI scheme) -> [IDEA-0009](idea-inventory.toml) (namespace resolution) -> [IDEA-0542](idea-inventory.toml) (Jini distributed leasing `id-lease`) and [IDEA-0561](idea-inventory.toml) (generalized petnames & multi-upstream resolver chains) -> [IDEA-0562](idea-inventory.toml) (leased namespace bindings & dispute trails). [IDEA-0008](idea-inventory.toml) + [IDEA-0019](idea-inventory.toml) -> [IDEA-0018](idea-inventory.toml) (knowledge layer); [IDEA-0010](idea-inventory.toml) (pinned guest/library profile `#5955`) -> [IDEA-0002](idea-inventory.toml) (ID core v1) -> [IDEA-0452](idea-inventory.toml) (starter app library as conformance suite).
- **Sovereignty & acceptance capstone:** [IDEA-0020](idea-inventory.toml) (residency framework) and core substrate chains converge on [IDEA-0021](idea-inventory.toml) (peer/hosted equivalence fixture) -> [IDEA-0052](idea-inventory.toml) (hosted Workers equivalence) -> [IDEA-0630](idea-inventory.toml) (4-shape migration & `POST /v1/import`); in parallel, [IDEA-0013](idea-inventory.toml) + [IDEA-0019](idea-inventory.toml) + [IDEA-0447](idea-inventory.toml) -> [IDEA-0455](idea-inventory.toml) (packaged friend hosting), and [IDEA-0647](idea-inventory.toml) (streaming `IDBUNDLE/2`) -> [IDEA-0185](idea-inventory.toml) (whole-node backup/restore), [IDEA-0630](idea-inventory.toml), and [IDEA-0633](idea-inventory.toml) (5-year runnable archive guarantee).

## The priority order

**The exact algorithmic ordering rule (Tier-Partitioned Priority-Queue Kahn's Topological Sort).** Every entry in `idea-inventory.toml` is ordered deterministically by script from the live `680`-node, `565`-edge DAG:

1. **Partition into five ordered strata:**
   - Actionable **Tier 1 foundations** (35 entries, including 8 partially landed)
   - Actionable **Tier 2 programmes** (128 entries, including 6 partially landed)
   - Actionable **Tier 3 items** (494 entries, including 14 partially landed)
   - **Landed** (9 entries sorted by tier and ID)
   - **Set aside** (9 entries sorted by ID)
2. **Compute global DAG metrics once across all 680 entries:**
   - `trans_unblocks(u)`: number of distinct nodes reachable from `u` along `unblocks` edges.
   - `direct_unblocks(u)`: number of direct `unblocks` neighbors of `u`.
   - `open_pen(u)`: `0` if `u` has `status = "open-issue"` or transitively unblocks any `open-issue` entry; else `1`.
   - `topo_depth(u)`: longest directed path length from any global root (`in_deg == 0`) to `u`.
   - `kind_r(u)`: `todo=0, half-design=1, proposal=2, idea=3, gap=4, open-question=5` (correctness defects outrank features on equal leverage).
   - `size_r(u)`: `S=0, M=1, L=2, XL=3` (smaller effort unblocks faster on ties).
3. **Schedule each actionable tier `T in {1, 2, 3}` via min-heap Kahn's sort:** maintain a priority queue of intra-tier ready nodes (`intra_tier_indeg(u) == 0`) keyed by the 7-tuple:
   `score(u) = (-trans_unblocks(u), -direct_unblocks(u), open_pen(u), topo_depth(u), kind_r(u), size_r(u), id)`.
   Because the final element is the unique canonical `IDEA-####` string, the ordering is 100% deterministic and zero-ambiguity.

### Tier 1 — all actionable foundations

| Rank | ID | Transitive | Direct | Open path | Depth | Kind | Size | Status | Metric tuple | Title |
| ---: | --- | ---: | ---: | --- | ---: | --- | --- | --- | --- | --- |
| 1 | IDEA-0001 | 84 | 9 | Yes | 0 | half-design | L | open-issue | `(-84, -9, 0, 0, 1, 2, 'IDEA-0001')` | Capability model: requested vs discovered-used sets |
| 2 | IDEA-0014 | 48 | 8 | Yes | 0 | proposal | M | open-issue | `(-48, -8, 0, 0, 2, 1, 'IDEA-0014')` | Store port boundaries: separate ports per store kind, no flattening |
| 3 | IDEA-0017 | 45 | 2 | Yes | 0 | todo | L | recorded | `(-45, -2, 0, 0, 0, 2, 'IDEA-0017')` | Signed-record substrate end-to-end slice (#9106) |
| 4 | IDEA-0003 | 43 | 6 | Yes | 0 | proposal | M | partially-landed | `(-43, -6, 0, 0, 2, 1, 'IDEA-0003')` | SQL/PGQ graph query as a capability boundary |
| 5 | IDEA-0009 | 38 | 6 | Yes | 0 | half-design | M | open-issue | `(-38, -6, 0, 0, 1, 1, 'IDEA-0009')` | Namespace resolution contract |
| 6 | IDEA-0007 | 38 | 2 | Yes | 0 | todo | L | open-issue | `(-38, -2, 0, 0, 0, 2, 'IDEA-0007')` | Store abstraction: lifecycle hooks and admission pipeline |
| 7 | IDEA-0568 | 37 | 3 | Yes | 1 | proposal | L | open-issue | `(-37, -3, 0, 1, 2, 2, 'IDEA-0568')` | Secondary covering indexes and incremental retraction table for GraphIndex |
| 8 | IDEA-0566 | 32 | 7 | Yes | 2 | proposal | L | open-issue | `(-32, -7, 0, 2, 2, 2, 'IDEA-0566')` | Wire GraphQueryIR evaluator directly onto GraphIndex with keyset pagination |
| 9 | IDEA-0008 | 27 | 7 | Yes | 0 | proposal | L | open-issue | `(-27, -7, 0, 0, 2, 2, 'IDEA-0008')` | Writer sets v2: view-as-object and set algebra |
| 10 | IDEA-0533 | 26 | 4 | Yes | 3 | proposal | M | partially-landed | `(-26, -4, 0, 3, 2, 1, 'IDEA-0533')` | One platform-declaration format for specializations |
| 11 | IDEA-0010 | 25 | 2 | Yes | 0 | proposal | M | partially-landed | `(-25, -2, 0, 0, 2, 1, 'IDEA-0010')` | Pin the guest/library profile (#5955) |
| 12 | IDEA-0534 | 22 | 4 | Yes | 4 | proposal | M | partially-landed | `(-22, -4, 0, 4, 2, 1, 'IDEA-0534')` | Capability requirements as preference-ordered clause expressions |
| 13 | IDEA-0005 | 18 | 4 | Yes | 0 | half-design | L | partially-landed | `(-18, -4, 0, 0, 1, 2, 'IDEA-0005')` | Accept-all ingest with writer-set views as the trust model |
| 14 | IDEA-0492 | 16 | 4 | Yes | 0 | proposal | M | open-issue | `(-16, -4, 0, 0, 2, 1, 'IDEA-0492')` | Declared store profile per namespace |
| 15 | IDEA-0004 | 12 | 7 | Yes | 0 | half-design | L | open-issue | `(-12, -7, 0, 0, 1, 2, 'IDEA-0004')` | The provider registry and declaration lifecycle |
| 16 | IDEA-0500 | 11 | 3 | Yes | 1 | proposal | L | open-issue | `(-11, -3, 0, 1, 2, 2, 'IDEA-0500')` | Query capabilities: attenuable references that name a graph read |
| 17 | IDEA-0571 | 10 | 3 | Yes | 3 | proposal | L | partially-landed | `(-10, -3, 0, 3, 2, 2, 'IDEA-0571')` | Paired-world non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels |
| 18 | IDEA-0015 | 8 | 1 | Yes | 3 | proposal | L | open-issue | `(-8, -1, 0, 3, 2, 2, 'IDEA-0015')` | Falcor-style path-set navigation |
| 19 | IDEA-0012 | 7 | 2 | Yes | 0 | half-design | M | open-issue | `(-7, -2, 0, 0, 1, 1, 'IDEA-0012')` | Model peer, link, storage, tier and namespace planes independently |
| 20 | IDEA-0572 | 6 | 5 | Yes | 2 | proposal | XL | open-issue | `(-6, -5, 0, 2, 2, 3, 'IDEA-0572')` | IdCapChain v2 and id-willow/v1 profile unifying p2panda logs, Willow 3D areas, Meadowcap, and delegation.rs |
| 21 | IDEA-0524 | 6 | 4 | Yes | 0 | proposal | L | open-issue | `(-6, -4, 0, 0, 2, 2, 'IDEA-0524')` | Platform declaration artefact |
| 22 | IDEA-0493 | 6 | 1 | Yes | 1 | proposal | M | open-issue | `(-6, -1, 0, 1, 2, 1, 'IDEA-0493')` | Journal-rebuild conformance test for every store profile |
| 23 | IDEA-0516 | 4 | 4 | Yes | 0 | proposal | L | open-issue | `(-4, -4, 0, 0, 2, 2, 'IDEA-0516')` | The six-cliff load-test programme |
| 24 | IDEA-0016 | 4 | 2 | Yes | 0 | half-design | M | recorded | `(-4, -2, 0, 0, 1, 1, 'IDEA-0016')` | One receipt contract for all artifacts |
| 25 | IDEA-0020 | 4 | 2 | Yes | 0 | half-design | L | open-issue | `(-4, -2, 0, 0, 1, 2, 'IDEA-0020')` | Residency framework: declarations, evidence, enforcement |
| 26 | IDEA-0525 | 3 | 2 | Yes | 1 | proposal | M | open-issue | `(-3, -2, 0, 1, 2, 1, 'IDEA-0525')` | Pre-flight: declared vs scanned vs offered, three-way |
| 27 | IDEA-0002 | 3 | 1 | Yes | 0 | proposal | M | partially-landed | `(-3, -1, 0, 0, 2, 1, 'IDEA-0002')` | ID core v1: app model and minimum capabilities |
| 28 | IDEA-0510 | 1 | 1 | Yes | 2 | gap | L | open-issue | `(-1, -1, 0, 2, 4, 2, 'IDEA-0510')` | Abuse controls at the grant |
| 29 | IDEA-0513 | 1 | 1 | Yes | 3 | gap | M | open-issue | `(-1, -1, 0, 3, 4, 1, 'IDEA-0513')` | World backup contract with rehearsed restore |
| 30 | IDEA-0021 | 1 | 1 | No | 0 | proposal | L | partially-landed | `(-1, -1, 1, 0, 2, 2, 'IDEA-0021')` | Peer/hosted equivalence fixture |
| 31 | IDEA-0517 | 1 | 1 | No | 1 | proposal | M | recorded | `(-1, -1, 1, 1, 2, 1, 'IDEA-0517')` | Measure the hot-world fan-out curve before raising the participant cap |
| 32 | IDEA-0018 | 0 | 0 | Yes | 0 | half-design | XL | open-issue | `(0, 0, 0, 0, 1, 3, 'IDEA-0018')` | Knowledge layer: stable notes, signed revisions, typed links |
| 33 | IDEA-0472 | 0 | 0 | Yes | 0 | proposal | S | open-issue | `(0, 0, 0, 0, 2, 0, 'IDEA-0472')` | Pinned Wasm determinism for replay |
| 34 | IDEA-0501 | 0 | 0 | Yes | 0 | proposal | M | open-issue | `(0, 0, 0, 0, 2, 1, 'IDEA-0501')` | Cursor-resume authority recheck, implemented |
| 35 | IDEA-0519 | 0 | 0 | No | 1 | proposal | M | recorded | `(0, 0, 1, 1, 2, 1, 'IDEA-0519')` | Blob GC safety under partition |

### Tier 2 — first 20 actionable programmes

| Rank | ID | Transitive | Direct | Open path | Depth | Kind | Size | Status | Metric tuple | Title |
| ---: | --- | ---: | ---: | --- | ---: | --- | --- | --- | --- | --- |
| 36 | IDEA-0615 | 44 | 10 | Yes | 1 | proposal | L | partially-landed | `(-44, -10, 0, 1, 2, 2, 'IDEA-0615')` | 6-level PurityLevel lattice and Dual-Vector World Purity Contract in id-caps |
| 37 | IDEA-0470 | 40 | 2 | Yes | 0 | half-design | S | open-issue | `(-40, -2, 0, 0, 1, 0, 'IDEA-0470')` | Source attribute on capability purity classes |
| 38 | IDEA-0468 | 39 | 4 | Yes | 1 | half-design | S | open-issue | `(-39, -4, 0, 1, 1, 0, 'IDEA-0468')` | Purity level as the set of input classes a re-run needs |
| 39 | IDEA-0542 | 33 | 14 | Yes | 1 | proposal | L | open-issue | `(-33, -14, 0, 1, 2, 2, 'IDEA-0542')` | Unified Jini-style distributed leasing contract across capabilities, grants, sessions, and namespaces |
| 40 | IDEA-0473 | 31 | 3 | Yes | 0 | proposal | M | open-issue | `(-31, -3, 0, 0, 2, 1, 'IDEA-0473')` | App-declared http.fetch source set |
| 41 | IDEA-0471 | 29 | 3 | Yes | 2 | proposal | M | open-issue | `(-29, -3, 0, 2, 2, 1, 'IDEA-0471')` | Declared and checked app purity level |
| 42 | IDEA-0479 | 21 | 1 | Yes | 3 | proposal | M | open-issue | `(-21, -1, 0, 3, 2, 1, 'IDEA-0479')` | Pre-join world facts |
| 43 | IDEA-0577 | 19 | 3 | Yes | 1 | proposal | M | open-issue | `(-19, -3, 0, 1, 2, 1, 'IDEA-0577')` | Reconcile id-render #5849 vocabulary.rs with runtime semantic/1 ALLOWED_SEMANTIC_KINDS and complete 10 fallthrough lowerers |
| 44 | IDEA-0536 | 19 | 1 | Yes | 5 | proposal | M | recorded | `(-19, -1, 0, 5, 2, 1, 'IDEA-0536')` | Client pre-flight with symmetric evaluation |
| 45 | IDEA-0583 | 18 | 4 | Yes | 6 | proposal | M | partially-landed | `(-18, -4, 0, 6, 2, 1, 'IDEA-0583')` | Explainable Pre-Flight Shortfall Tree and mutually inspectable SessionCapabilityAgreement handshake |
| 46 | IDEA-0616 | 15 | 6 | Yes | 1 | proposal | M | recorded | `(-15, -6, 0, 1, 2, 1, 'IDEA-0616')` | Strict Deterministic Wasmtime Engine Pool (DeterminismProfile::StrictV1, memory_init_cow=false) in sandbox.rs |
| 47 | IDEA-0578 | 15 | 6 | Yes | 2 | proposal | L | open-issue | `(-15, -6, 0, 2, 2, 2, 'IDEA-0578')` | semantic/2 cross-platform component expansion (12 new portable component kinds with 7-platform degradation) |
| 48 | IDEA-0532 | 15 | 3 | Yes | 1 | proposal | M | recorded | `(-15, -3, 0, 1, 2, 1, 'IDEA-0532')` | Component translatability catalogue with named degradations |
| 49 | IDEA-0539 | 12 | 4 | Yes | 7 | proposal | M | partially-landed | `(-12, -4, 0, 7, 2, 1, 'IDEA-0539')` | Platform conformance kit: honesty, semantics, journal |
| 50 | IDEA-0046 | 12 | 1 | Yes | 0 | half-design | XL | open-issue | `(-12, -1, 0, 0, 1, 3, 'IDEA-0046')` | Metered fuel budget lifecycle |
| 51 | IDEA-0022 | 11 | 5 | Yes | 0 | todo | L | open-issue | `(-11, -5, 0, 0, 0, 2, 'IDEA-0022')` | First provider family: kv, blob, http.fetch, notify |
| 52 | IDEA-0639 | 11 | 4 | Yes | 2 | proposal | L | recorded | `(-11, -4, 0, 2, 2, 2, 'IDEA-0639')` | Six-vector attenuatable and leasable QuotaCap capability tokens with DRF scheduling |
| 53 | IDEA-0558 | 11 | 3 | Yes | 1 | proposal | L | partially-landed | `(-11, -3, 0, 1, 2, 2, 'IDEA-0558')` | Verified fast journal replay: weak-key-guarded Ed25519 batch verification, signed checkpoint chains, O(log N) skip-links, and anti-spam index |
| 54 | IDEA-0033 | 10 | 2 | Yes | 0 | proposal | XL | open-issue | `(-10, -2, 0, 0, 2, 3, 'IDEA-0033')` | Adapter certification fixture pack (#5814 §7) |
| 55 | IDEA-0505 | 8 | 4 | Yes | 3 | proposal | L | open-issue | `(-8, -4, 0, 3, 2, 2, 'IDEA-0505')` | Live queries: declared query + journal position, with attributed retractions |

### Tier 4 — the set-asides (`IDEA-0433..IDEA-0441`, 9 entries)

The nine recorded set-asides remain unchanged so rejected, superseded, or duplicate filings are never re-mined: per-user Turso rehome (superseded by per-tenant D1 `#15538`), P8.1 time-and-witnesses (`#802` ruling), six duplicates (`#4071`, `#4455`, `#3187`, `#16019`, `#14270`, `#14272`), and two rejected-as-unmeasurable items (`#3438`, `#1401`).

## Phase 1 & Phase 2 reconciliations, technical seams, and source records

**Gap pass findings (upstream rows unchanged).** Phase 1 Tracks A–I researched every Phase 0 gap-pass entry (`IDEA-0442..IDEA-0457`). Because upstream rows are authoritative, those rows keep upstream's `inferred`/tier values; the findings live in this branch's new rows and their edges instead: `IDEA-TF-11` (fantasy consoles) and `IDEA-TI-03` (time-travel journal debugger) are mapped onto `IDEA-0453` and `IDEA-0456` in the traceability matrix, and Track B's license/archive findings for `IDEA-0442`/`0443` (Apache-2.0 `SuiteSparse:GraphBLAS` over a CC-BY-NC-4.0 crate; Apache-2.0 NATS JetStream over archived BSL-1.1 Redpanda) are in the Track B record. Proposed promotions are listed, not applied, in the aggregation record §4.2.

**Live GitHub observations (proposed, not applied).** The read-only pulse of `2026-12-03T13:45Z` found closed issues behind several upstream `open-issue` rows (Phase 0, Track E `#18618`/`#18620`/`#18621`/`#18622`, and `20` upstream Phase 2 rows). Those rows are left exactly as upstream recorded them; the observed states and the status each would move to are tabulated in the aggregation record §4.1–§4.3 for a follow-up upstream reconciliation.

**Three cross-track technical seams resolved:**
1. **Wasmtime `memory_init_cow` (Track G vs Track H):** Dual-Engine Pool architecture in `sandbox.rs` keyed by distinct `MODULE_CACHE_SALT`/`runtime_profile_id` — isolated `DeterminismProfile::StrictV1` (`memory_init_cow(false)`, `IDEA-0616`) for certified `L1/L2/L3/L6` compute vs isolated `RuntimeProfile::PooledHubV1` (`PoolingAllocationConfig` + `memory_init_cow(true)` + hibernation, `IDEA-0627`) for high-density `L4/L5` hubs, with post-instantiation fuel metering gated as future `StrictV2`.
2. **`id-sim` name collision (Track F vs Track I):** Pure Roc simulation/ECS SDK renamed **`id-sim-sdk`** (`IDEA-0612`); Rust network/storage fault simulator renamed **`id-netsim`** (`IDEA-0635`).
3. **Scoped filesystem capability (Track B vs Track D):** Standardized on **`fs.scoped`** (`fs.scoped.read`/`fs.scoped.write`, scoped `per-world-user | per-world | per-user`, matching shipped `fs.sandbox.{read,write}` and superseding alias `fs.path.scoped`) paired with separate wildcard-excluded **`fs.host.explicit`** (`IDEA-0556`).

**Phase 1 dated research records (all 9 tracks landed in `doc/`):**

- **Track A (History & Prior Art, 14 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Track B (Data: Stores, Graphs, Blobs, Journals & Namespaces, 11 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Track C (The Graph Layer: Access, Query & OCAP, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Track D (Platforms: Components, Specializations, Caps, Kitty & ECS, 15 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Track E (Protocols & Transports Audit, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Track F (Apps: Graph Apps, Starter Library, Consoles, Assets & Roc, 22 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Track G (6-Level Purity & Reproducibility Taxonomy, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Track H (Scale Cliffs, 4-Shape Hosting & Reflection Memo, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- **Track I (Cross-Cutting Gap Areas (All 10 Domains), 22 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)

**Phase 2 aggregation record & Placeholder-ID issue manifest:**
- Aggregation report (complete 132-row traceability table, seam rulings, reconciliations, priority derivation): [`doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md)
- Machine-readable Placeholder-ID manifest (85 deduplicated net-new `[[candidate_issue]]` entries with 85/85 acyclic `depends_on`, 612/612 full-646 contracted quotient acyclic, 23/23 convex multi-idea bundles, and 100% live-verified labels + 75 live-verified `OPEN` `[[cross_link_comment]]` targets; zero GitHub write mutations performed): [`doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/candidate-issues.toml`](https://github.com/developing-today/code/blob/main/doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/candidate-issues.toml)
**Phase 4 standing reflection record:**
- Living book chapter: [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md) (summarizes Pass 1 follow-ups `IDEA-0651..IDEA-0656` and recomputed priority shifts)
- Dated immutable report: `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md`

## Keeping this inventory live

- **IDs are stable.** Never renumber. New ideas append at the end with the next free `IDEA-####` (next append after `IDEA-0682`; retain all historical gaps).
- **One entry per idea.** When work files an issue from `candidate-issues.toml`, add the real GitHub issue number to `issues`, flip `status` to `"open-issue"`, and replace the placeholder ID in any PR bodies that referenced it (the placeholder-ID protocol in [#18437](https://github.com/developing-today/code/issues/18437)).
- **Status moves, entries don't die.** An entry whose idea lands becomes `status = "landed"` (or `"partially-landed"` while follow-up slices remain) with the landing PR/paths in `sources`; a rejected idea becomes `status = "set-aside"` with the ruling recorded.
- **Keep graph symmetry and priority live.** Every `IDEA-####` token in `depends_on` must carry its reciprocal token in `unblocks`, with zero cycles and zero landed rows waiting on an actionable prerequisite; do not add Tier 1 prerequisites that point to Tier > 1 (the few upstream-owned exceptions are listed in the dependency-graph section). Re-run the Priority-Queue Kahn sort whenever Phase 3 or Phase 4 changes the graph materially.

## Change log

- 2026-12-11 — Marked IDEA-0318 landed with #22376 / PR #22454: remove unsupported `presence.set`, retain connection-scoped presence, and guard the seven-tool surface and unknown-name behavior. Re-derived TOML status counts: 435 recorded, 183 open-issue, 18 partially-landed, 6 landed, 9 inferred, 9 set-aside (660 total).
- 2026-12-11 — Marked IDEA-0019 landed after merged PR #22419 completed #22072's runtime handler-dispatch and extension-decoding acceptance. Added the merged PR to the inventory sources; current TOML status counts are 437 recorded, 183 open-issue, 18 partially-landed, 4 landed, 9 inferred, and 9 set-aside. Refs #18437.
- App acceptance update — Attached the checklist export [#21871](https://github.com/developing-today/code/issues/21871) to IDEA-0602 and IDEA-0604, and the user-session follow-up [#21887](https://github.com/developing-today/code/issues/21887) to IDEA-0663. The [current pickup map](current-issue-map.md#app-pickup-after-the-december-10-census) records the demonstrated real-service and fixture scopes.

- 2026-12-10 — Reconciled 69 historical issue mappings from the dated filing census and attached four new pickup issues to existing ideas. Open-issue reachability is reflected in the priority tables.

- 2026-12-10 — Added 8 published pickup issues, audited reciprocal edges, and recomputed the displayed Tier 1 and Tier 2 priority tables.

- 2026-12-08 — Phase 4 Pass 2 sync: promoted 6 additional contract/security rows (`IDEA-0571` paired-world NI-1 query/nav/cap non-interference; `IDEA-0583` BLAKE3 `SessionCapabilityAgreement` & remediation; `IDEA-0651` agreement diffing & silent-narrowing approval policy; `IDEA-0652` epoch parity-drift detector; `IDEA-0653` multi-slot purity regression gate; `IDEA-0558` weak-key admission guard & multi-scalar batch Ed25519 replay) from `recorded` to `partially-landed` and expanded `IDEA-0615` sources (`ceiling_audit.rs` purity findings + `used_caps::PurityPartition::derived_level`), bringing counts to `512 recorded`, `105 open-issue`, `17 partially-landed`, `9 inferred`, `9 set-aside`, `0 landed` across the unchanged `652`-entry / `516`-edge DAG. Refs #18437.
- 2026-12-06 — Phase 4 foundational contract sync & Pass 1 reflection memo: promoted 11 foundational contract rows (`IDEA-0446`, `0447`, `0449`, `0450`, `0451`, `0452`, `0529`, `0533`, `0534`, `0539`, `0615`) to `partially-landed` with landed `id-caps`/`id-core`/`id-store` module paths, appended 6 standing 3m/1y/2y/5y reflection follow-ups (`IDEA-0651..IDEA-0656`), and recomputed the unified DAG and Priority-Queue Kahn tables (`652` entries, `516` symmetric edges, next free `IDEA-0657`; reflection records in [Routine-user reflection memo: 3 months, 1 year, 2 years, and 5 years](research-reflection-memo.md) and `doc/2026-12-06T12-55-00Z_report_id-phase4-reflection-memo/README.md`). Refs #18437.
- 2026-12-03 — Phase 2 aggregation (this branch), rebased onto upstream's inventory (`IDEA-0001..IDEA-0541`, numbering authoritative): this branch's 109 surviving ideas renumbered `IDEA-0542..IDEA-0650`, 9 merged into upstream rows, graph/priority order/candidate manifest recomputed (646 entries, 498 edges, 85 candidates, 75 cross-links; old-to-new table in the aggregation record §8). Upstream rows kept verbatim apart from additive symmetric `depends_on`/`unblocks` tokens; live-GitHub status observations recorded as proposals only. Refs #18437.
- 2026-12-02 — created: Phase 0 inventory (457 entries) from the six-shard corpus mine, with the dependency graph, the priority order and its rule, and the 16-entry gap pass. Refs #18437.
