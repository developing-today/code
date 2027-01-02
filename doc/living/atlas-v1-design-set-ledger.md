---
created: 2026-12-02
last-modified: 2026-12-20
revision: 10
---

# Atlas v1 design-set ledger (#9091)

This ledger tracks the Atlas v1 design mill started by
[#9091](https://github.com/developing-today/code/issues/9091) under epic
[#8983](https://github.com/developing-today/code/issues/8983). For each of the
nine workstreams in the
[proto design](../2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md) (§A to
§I), it records three things: which versioned design on `main` carries it,
which implementation issues are filed, and what is still missing before
#9091's acceptance boxes can be ticked.

It is a map, not a design. It settles no open question. In particular it
leaves #9084's reference-vs-copy question and the Metadata doctrine (§C)
exactly where they stand.

## 1. Statement inventory (acceptance box 1)

Proto design §J maps 34 statements from the 2026-11-12 directive to a home
issue. Rechecked on 2026-12-02 against the live issues:

- All 34 statements still have a home: every row names one of #9091 to
  #9101, and each of those issues exists.
- None of the homes moved. Three of them are now closed as completed: #9094
  (research, folded into §B), #9096 (§D) and #9100 (§H). Their rows stay
  mapped through the closed issue and its design.
- Unmapped statements: none.

The reviewer pass over the full design set ran on 2026-12-03, once every
workstream had a design. Its record is in section 1.1.

### 1.1 Reviewer pass (2026-12-03)

What was checked:

- Every relative link in this ledger resolves to a file on `main`.
- Every workstream issue and every implementation issue in section 2 was
  reread from the GitHub REST API, and the table now shows those states.
- At the original r8 pass, native counts were #9092: 8, #9096: 4,
  #9097: 10, #9099: 8, #9100: 4, #9101: 6, and B/C/F: 0. This is the
  historical census, superseded by the 2026-12-04 rows below; prose-linked
  existing B/D/F work has since been attached without duplication.

One gap was found, in §C. The Metadata design's §7 names a shared reader
(slice 2) and its conformance tests (slice 6). #9073 and #9074 landed PM
parse/preserve/index support, not complete registered-coercion projection.
The general Atlas corpus-envelope reader is still absent; the distinct VFS
location-profile projector already exists under #14177/#18487. That covers relocating mistyped fields to
extras, applying only lossless coercions, and falling back closed on an
unknown sensitivity. The conformance test in
`pkgs/atlas-search/crates/atlas-core/tests/metadata_conformance.rs` says so
itself. It deliberately leaves three cases in
`pkgs/atlas-search/fixtures/atlas-metadata-v1.json`
(`atlas-v1-invalid-sensitivity`, `atlas-v1-coercion` and
`atlas-v1-unknown-closed-enum`) unasserted. They are marked
`executable: false` and record the expected projection, to serve as the
oracle when a reader exists.

The original r8 pass filed nothing because §7 enumerated design slices.
The 2026-12-04 routing amendment (§7.1) makes the remaining independently
verified gaps granular follow-on work without changing the doctrine. The
[Metadata audit](../2026-11-13T00-20-00Z_design_atlas_v1_program/metadata-gap-audit.md)
and [reviewed ticket specs](../2026-11-13T00-20-00Z_design_atlas_v1_program/metadata-implementation-issues.md)
distinguish the missing corpus reader from existing PM/VFS support; they
also record the Atlas fixture-drift gap. Original audit observations are
dated evidence, not claims that the follow-on code is implemented.

## 2. Workstream ledger

States and native relations were reread through `fleet gh` on 2026-12-04.
Existing B legs, F measurement #13107 and D remediation #12406 were attached
to their workstreams rather than refiled. A closed issue is not automatically
an implementation success: #17643 is closed **not planned**; its parent
#13458 remains open.

| §   | Workstream issue                   | Versioned design on `main`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Implementation issues                                                                                                                                                                                                                                                                                    | Status for #9091                                                                                                                                                                                                                                           |
| --- | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A   | #9092 search v1 (open)             | [Search v1 design](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md) (#18616), building on the ID/Atlas summit Part C and the D1 tenant hot cache (#9134).                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Native children #18627 to #18634 (A1 to A8): six closed, A6 (#18632) and A7 (#18633) open. Linked: #10154 and #10166 (open) name A4 as their watermark publisher; #9133 (open) keeps storage benchmarks.                                                                                                 | Design done. Benchmark results wait on A6 (#9092 acceptance item 2).                                                                                                                                                                                       |
| B   | #9093 backup mesh (open)           | [Backup mesh design](../2026-11-23T16-34-18Z_design_backup_mesh/note.md), with the [#9094 research](../2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094/2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094.md) folded in.                                                                                                                                                                                                                                                                                                                                                                                        | 13 native children: #13455–#13459, #13461–#13463, #14247, #14250, #14251, #17628, #17643. Open: #13455–#13458, #13461, #13463, #14250, #14251; the other five closed (#17643 not planned).                                                                                                               | Design done. Implementation under way.                                                                                                                                                                                                                     |
| C   | #9095 Metadata (open)              | [Metadata schema v1 and evolution doctrine](../2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Native C-META children: #19497 registry, #19503 reader, #19505 conformance, #19502 exact-byte identity, #19506 eight-writer adoption, #19510 residual PM projection parity (all open). Existing #9073/#9074 PM and #14177/#18487 VFS remain closed. #9095 stays open as the breaking-change parking lot. | Design done; five Atlas tasks 27335/27336/27338/27339/27340 plus PM parity task27342 verified. C01/C06 queued; C02–C05 blocked by exact hard issue edges, worker null, broker rechecked, effective 900s cadence/72h TTL. No implementation-complete claim. |
| D   | #9096 classification (closed)      | [Classification model v1](../2026-11-21T21-32-00Z_design_atlas_classification_model_v1.md).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Native children #12402–#12405 closed; existing remediation #12406 open and now attached. Closed design is not remediation completion.                                                                                                                                                                    | Design done; remediation #12406 remains open.                                                                                                                                                                                                              |
| E   | #9097 ingestion (open)             | [Continuous-ingestion design](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md), built on the [sources inventory](../atlas-sources-inventory.md) (#9097 acceptance item 1), the [C8 report-ingestion design](../2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation.md) (#9576) and the [Muse import contract](../2026-11-26T08-18-36Z_design_atlas_muse_import_contract_13607/note.md) (#13607).                                                                                                                                                | Native children #18759 to #18768 (E1 to E10): all ten closed. Linked: #6023, #8622, #8626, #14162 closed; #9576 and #12304 open.                                                                                                                                                                         | Design done; ten implementation slices closed. Schedule enabling still needs runner/config/registry/run evidence, not a person answer (questions Q3).                                                                                                      |
| F   | #9098 economics (open)             | Explicitly folded into [Part C evidence/placement design](../2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md#atlas-workstream-f-incorporation-2026-12-04-9098--9091); dated inputs: [composition report](../2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098/2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098.md), [cost bound](../2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098/2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098.md), [hydration bench](../2026-11-27T04-30-00Z_bench_atlas_hydration_9098/2026-11-27T04-30-00Z_bench_atlas_hydration_9098.md). | Native child #13107 D1 hot-cache measurement (open); retains its #9134 technical dependency.                                                                                                                                                                                                             | By the proto design, §F produces measurements for #9084 and never settles it. Remaining: #13107.                                                                                                                                                           |
| G   | #9099 query-as-data (open)         | [Query-as-data design](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md) (#18605).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Native children #18607 to #18614 (G1 to G8): all eight closed.                                                                                                                                                                                                                                           | Design done; all eight implementation issues closed. No archive compaction enabled by this mill.                                                                                                                                                           |
| H   | #9100 VFS (closed)                 | [Workstream H design](../2026-11-24_design_atlas_vfs_workstream_h_9100.md) with slices [H1](../2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/note.md), [H2](../2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md), [H3](../2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md), [H4](../2026-11-24_design_atlas_vfs_h4_offline_tier_14180.md).                                                                                                                                                                                                                                     | Native children #18487 to #18490, all closed.                                                                                                                                                                                                                                                            | Design done. Implemented.                                                                                                                                                                                                                                  |
| I   | #9101 worker instructions (closed) | [Worker search instructions design](../2026-12-03T08-10-00Z_design_atlas_worker_search_instructions_9101/note.md): one canonical search section (r1), copied verbatim to every worker surface.                                                                                                                                                                                                                                                                                                                                                                                                                                               | Native children #18936, #18938 to #18942 (I1 to I6): all six closed.                                                                                                                                                                                                                                     | Design and six rollout slices closed; see the dated audit for readback evidence.                                                                                                                                                                           |

Closure-comment reconciliation: B's #17643 closed as a duplicate of #17640,
which closed as superseded by **#14943** (open, parent #14866, blocked by
#14942). This is the existing D1-plane backup/DR follow-through; retain its
own hierarchy and link it rather than refile/reparent it. #13458 remains
open. Closed/superseded nodes are not successful live backup evidence.

### 2.1 Version crosswalk (2026-12-04 reconciliation)

Workstream version labels are not release claims. **V1 is the dated observed
baseline**, including missing behavior; **V2 is the strong-v1 target** in the
linked workstream design. Later horizons reuse existing designs rather than
creating a parallel set. A baseline remains a historical observation after a
slice lands; the live issue census, not a silently rewritten baseline, records
implementation progress.

| Workstream | V1 baseline → V2 target                                                                                                                                       | Later vision, already owned elsewhere                                                                                                                                                                                                                                   |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A          | Search design §0 → §§2–6: honest flags, measured serving shape, bounded cache and mixed spaces.                                                               | [#6020](../2026-11-11T03-45-00Z_design_atlas_v2_v4/2026-11-11T03-45-00Z_design_atlas_v2_v4.md) §4.1 retrieval and §4.5 classification-aware retrieval; no recall/latency result inferred from a design.                                                                 |
| B          | Backup design §1 → topology, copy and restore verification in §§2–9, with #9094's measured economics incorporated.                                            | [Part C V4](../2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md#v4--evidence-gated-economics-and-scale-extensions): evidence-gated economics and recovery, not a new backup topology.                                                             |
| C          | Existing PM shapes and Atlas legacy/current fixtures → one versioned envelope and permanent old-version projection; implementation routed by Metadata §7.1.   | Metadata §5: additive revisions and the explicit breaking-batch/reclassification procedure. No schema bump is authorized by filing implementation work.                                                                                                                 |
| D          | Existing sensitivity ladder and boundary inputs → per-embed classification, exclusions, final-surface disclosure and auditable remediation.                   | #6020 §4.5 (V2-S through V4-S); later retrieval cannot widen disclosure.                                                                                                                                                                                                |
| E          | Ingestion design §0's manual adapters → cursor-driven sweeps, hint-only hooks, promote watermark and recount in §§2–6.                                        | #6020 §4.4 self-curation and §4.7 agent-facing corpus, retaining the declared source/classification boundary.                                                                                                                                                           |
| F          | Composition and storage-cost measurements are the dated baseline → equivalent-path hydration/cache measurements are the next evidence stage.                  | Fold into [Part C V2–V4](../2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md): storage harness, tenant hot-cache measurements and evidence-gated placement. F supplies Atlas measurements to #9084; it never decides reference-versus-copy or GC. |
| G          | Query-as-data §0's trace/retained-object baseline → additive trace provenance, query embeds and a distinct answer archive.                                    | #6020 §4.1 feedback and §4.3 lineage; Part C §9140 retained history. A serving cache is never the archive.                                                                                                                                                              |
| H          | VFS §1's existing #9115 backend → versioned location profiles and an aggregated transactional lookup index, with Basin/Parquet evaluated rather than assumed. | Part C V4 scale extensions and #6020 §4.2 provenance resolution; storage/GC authority remains #9084's.                                                                                                                                                                  |
| I          | Worker-instructions §0's dated flag/copy inventory → canonical section, verbatim rollout and live saved-prompt readback.                                      | #6020 §4.7 agent-facing corpus. Future instructions change only after the surface they teach exists.                                                                                                                                                                    |

## 3. What #9091 still needs

By acceptance box:

- **Box 1, inventory:** 34/34 statement cells and homes match proto §J;
  zero unmapped. See [acceptance audit](../2026-11-13T00-20-00Z_design_atlas_v1_program/acceptance-audit.md).
- **Box 2, versioned designs:** A/B/C/D/E/G/H/I designs already merged;
  F's explicit Part C fold and the V1 → V2+ crosswalk above are part of the
  remaining reconciliation PR, not yet a claim that the branch has landed.
  The statement/question reconciliation landed via #19504
  (`ece97fd2ffb9ee4e7a86f492816c7ba465f74d43`); Metadata routing, receipts,
  queue proof and Q10 landed via #19518
  (`6bb4e08da946db63ee68f4245fce3dca6a4a394a`).
  [Prior-art reconciliation](../2026-11-13T00-20-00Z_design_atlas_v1_program/research-reconciliation.md)
  maps existing research/options, evidence and reversal conditions per A–I.
- **Box 3, granular issues:** B/D/F existing issues are attached natively;
  A/E/G/H/I already have granular children. C's five Atlas slices are filed
  (#19497, #19502, #19503, #19505, #19506), plus the fresh-review-confirmed
  small PM parity tail #19510. Pilot tasks exist; GitHub and queue hard edges
  are independently verified. C01/C06 are queued with no prerequisites;
  C02–C05 are blocked with exact `blocked_deps`, worker null and broker
  observations of open prerequisites. Raw queue interval is null; observed
  last-check→next-check is 900s, with 72h TTL. Labels alone were not treated
  as sufficient and the initial unsafe state was repaired before acceptance.
  See [machine-readable receipts](../2026-11-13T00-20-00Z_design_atlas_v1_program/metadata-issue-receipts.json);
  final body/label/relation/task readback and fresh review must agree before
  this box is checked on #9091.
- **Box 4, questions:** [Q1–Q10 decision register](../2026-11-13T00-20-00Z_design_atlas_v1_program/questions.md)
  records options, recommendations, defaults and operational prerequisites;
  it links the historical [batch](../2026-12-03T08-15-00Z_questions_atlas_v1_drew_batch_9091/note.md).
  Acceptance permits decisions **or batching**; it does not wait for a
  person. No schedule, backfill, compaction or data-access expansion is
  enabled here.
- **Box 5, current checklist:** the [fresh whole-deliverable judge](../2026-11-13T00-20-00Z_design_atlas_v1_program/full-acceptance-review.md)
  approves the actual diff and five-box evidence; B1/B2 are resolved.
  Only final merge/main readback and #9091 checklist update remain. Do not
  infer completion from an epic's closed state or a pre-merge approval.

**Next concrete follow-through:** C reader/producer implementation, A6/A7
measurement reports, B mesh legs, D #12406 remediation, and F #13107 live
measurement stay in their existing workstreams. They are not represented as
completed by design-mill acceptance. #9095 stays open as the breaking-change
parking lot; #9084 retains reference-versus-copy and GC authority.

## 4. Cross-Programme & Live Surface Cross-Links (2026-12-20)

Added additively in Wave 5 to connect Atlas (`#8983`, `#9091`) directly with every active programme epic, per-game docs index, Drive exchange, and live Cloudflare/Fleet surface:

| Surface / Programme               | Tracking Issues / Epics                                            | Repo Docs / Live URLs                                                                                                                             | Notes                                                                                                                                                                                      |
| --------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Patch Programme Epic**          | `#20785`, `#27621`–`#27623`, `#28658`, `#28662`, `#28687`          | [`../program-status-tracker/README.md`](program-status-tracker/README.md)                                                                         | Wave 4 landed **62** verified Drive series (PRs `#28657`, `#28681`, `#28684`, `#28685`), Draft PRs `#28683`/`#28686`, 264 `#21513` held (`1Uze7kiegjxSH7YDRBq9MPvHcFmzaPuvc`)              |
| **ROC Arcade Catalog & Program**  | `#28437`, `#28438`, `#28443`–`#28455`, `#28315`–`#28324`           | [`../roc-arcade-program/games/INDEX.md`](../roc-arcade-program/games/INDEX.md)                                                                    | PR `#28654` (`cabda43f`): 4 dossiers, 298-entry index, 20 full-detail specs; Draft PR `#28655` (CI-gated `.roc` code)                                                                      |
| **Cross-Domain Research Catalog** | `#28659`, `#28661`, `#28663`, `#28664`–`#28669`                    | [`research-catalog/README.md`](research-catalog/README.md)                                                                                        | 34 entries (+8 Pass 1 starter drafts, 5 Pass 2 queued); `#28661` tracks BM25 + `[[` Launchpad-to-Atlas bridge                                                                              |
| **Super World & Launchpad**       | `#27657`, `#27658`–`#27668`, `#27681`–`#27692`, `#28140`, `#28142` | `https://id-launchpad.developing-today.workers.dev` (HTTP 200 @ `1231b38d`), [`../super/status.md`](../super/status.md)                           | `#28140`/`#28142` verified clean; `#27692` batching reduced 96g burst p50 `232.4 → 55.2 ms`, p95 `364.3 → 234.3 ms`                                                                        |
| **Hosted Edition / Cloudflare**   | `#27686`, `#28660`, `#17373`                                       | `https://id-hosted-worker.developing-today.workers.dev` (HTTP 503 fail-closed), `https://id-explorer.developing-today.workers.dev` (Access-gated) | PR `#28656` (`6d18de6a`), GHA `50694208149` & `50694568454` green; D1 `daf46d3c-3961-4ed7-8318-cf0bec6d2294` (schema v5); US/EU R2 live; WFP `10121` & FedRAMP `10003` tracked on `#28660` |
| **Unified PM/ID & Fleet**         | `#25896`, `#25900`, `#25907`                                       | PR `#28651` (`2c695b42`, closed `#25900`), PR `#28652` (`94319ed2`, closed `#25964`)                                                              | `version_core` 31/31 tests; `#25907` exception Worker snapshots preserved                                                                                                                  |
| **Multi-Transport & Turso**       | `#13926`, `#8805`                                                  | [`turso-cloudflare-integration.md`](turso-cloudflare-integration.md)                                                                              | `#8805` blocked on missing `turso` CLI/tokens; `#13926` cross-linked via `webtransport-webrtc` & `bbs-doorsys-fossil`                                                                      |

## Change log

- r1 (2026-12-02): First ledger. Statement inventory rechecked with zero
  unmapped statements. Workstreams A to I mapped to their designs on `main`
  and their implementation issues, with the four missing designs named.
- r2 (2026-12-02): §G designed (#18605) and its slices filed as #18607 to
  #18614.
- r3 (2026-12-02): §A designed (#18616), slices filed as #18627 to #18634;
  §G's search-history correction noted on #18609.
- r4 (2026-12-03): §E designed (continuous ingestion, #9097), slices filed
  as #18759 to #18768; only §I is still missing a design.
- r5 (2026-12-03): §I designed (worker search instructions, #9101), slices
  filed as #18936 and #18938 to #18942; every workstream now has a design.
- r6 (2026-12-03): box 4's questions batched to Drew with options and
  recommendations.
- r7 (2026-12-03): box 1's reviewer pass recorded (section 1.1). Section 2
  reread from the live issues; the §C Atlas reader gap is noted on its row.
- r8 (2026-12-03): section 1.1 now names the fixture file that holds the
  three non-executable cases.
- r9 (2026-12-04): distinguish general Atlas/PM/VFS readers; file and cover
  missing Atlas slices rather than refile existing implementations; attach
  existing B/D/F issues; refresh E/G/I and B dispositions; record V1/V2+
  crosswalk, explicit F fold and per-workstream prior art. #19504 lands the
  statement/questions slice; final acceptance remains evidence/review-gated.
- r10 (2026-12-20): Added §4 cross-linking Atlas (`#8983`, `#9091`) to `#20785`, `#28437`/`#28438`/`#28443`–`#28455`, `#28315`–`#28324`, `#28140`/`#28142`, `#27657`/`#27686`/`#27692`, `#25896`/`#25900`, `#13926`, `#8805`, new Root Epics `#28658`/`#28659`, issues `#28660`–`#28669`/`#28687`, and live Cloudflare URLs.

## Schedule-registry cross-reference

Recurring Atlas documentation, search test, and repository book jobs related to this design-set ledger are tracked in [doc/fleet-schedule-registry.md](../fleet-schedule-registry.md):

- **Surface 4 (GitHub Actions schedules):**
  - `atlas-docs.yml` (`push` to `main`, `17 7 * * *` daily UTC + `workflow_dispatch`).
  - `atlas-search-pr.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `atlas-search-worker-tests.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).
  - `code-book-docs.yml` (`push` to `main`, `17 7 * * *` daily UTC + `workflow_dispatch`).
