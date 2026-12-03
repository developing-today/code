---
created: 2026-12-02
last-modified: 2026-12-03
revision: 8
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
- Native sub-issue counts match the table: #9092 has 8, #9096 has 4, #9097
  has 10, #9099 has 8, #9100 has 4 and #9101 has 6. #9093, #9095 and #9098
  have none, and their issues are linked instead.

One gap was found, in §C. The Metadata design's §7 names a shared reader
(slice 2) and its conformance tests (slice 6). The PM side of both landed
through #9073 and #9074. The Atlas side has not: no Atlas reader projects a
document through the doctrine yet. That covers relocating mistyped fields to
extras, applying only lossless coercions, and falling back closed on an
unknown sensitivity. The conformance test in
`pkgs/atlas-search/crates/atlas-core/tests/metadata_conformance.rs` says so
itself. It deliberately leaves three cases in
`pkgs/atlas-search/fixtures/atlas-metadata-v1.json`
(`atlas-v1-invalid-sensitivity`, `atlas-v1-coercion` and
`atlas-v1-unknown-closed-enum`) unasserted. They are marked
`executable: false` and record the expected projection, to serve as the
oracle when a reader exists.

The design says its §7 slices are not new queue issues and that #9095 owns
them, so this pass files nothing. The gap is recorded here and on the §C row,
next to the producers that will need that reader.

## 2. Workstream ledger

States were read from the GitHub REST API on 2026-12-03.

| §   | Workstream issue                 | Versioned design on `main`                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Implementation issues                                                                                                                                                                                    | Status for #9091                                                                                                                                                          |
| --- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A   | #9092 search v1 (open)           | [Search v1 design](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md) (#18616), building on the ID/Atlas summit Part C and the D1 tenant hot cache (#9134).                                                                                                                                                                                                                                                                                                                         | Native children #18627 to #18634 (A1 to A8): six closed, A6 (#18632) and A7 (#18633) open. Linked: #10154 and #10166 (open) name A4 as their watermark publisher; #9133 (open) keeps storage benchmarks. | Design done. Benchmark results wait on A6 (#9092 acceptance item 2).                                                                                                      |
| B   | #9093 backup mesh (open)         | [Backup mesh design](../2026-11-23T16-34-18Z_design_backup_mesh/note.md), with the [#9094 research](../2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094/2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094.md) folded in.                                                                                                                                                                                                                                         | #13455, #13456, #13457, #13458, #13461, #13463, #14250, #14251 open; #13459, #13462, #14247, #17628, #17643 closed. Linked, not native children. Unchanged since r1.                                     | Design done. Implementation under way.                                                                                                                                    |
| C   | #9095 Metadata (open)            | [Metadata schema v1 and evolution doctrine](../2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md).                                                                                                                                                                                                                                                                                                                                                                                 | #9073, #9074 (PM side), #14177 and #18487 (VFS profile) closed. #9095 stays open on purpose as the parking lot for breaking changes.                                                                     | Design done. The Atlas-side reader for design §7 slices 2 and 6 is not built yet (section 1.1), and Atlas corpus producers adopting it are not filed as their own issues. |
| D   | #9096 classification (closed)    | [Classification model v1](../2026-11-21T21-32-00Z_design_atlas_classification_model_v1.md).                                                                                                                                                                                                                                                                                                                                                                                                   | #12402, #12403, #12404, #12405, all closed, native children.                                                                                                                                             | Done.                                                                                                                                                                     |
| E   | #9097 ingestion (open)           | [Continuous-ingestion design](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md), built on the [sources inventory](../atlas-sources-inventory.md) (#9097 acceptance item 1), the [C8 report-ingestion design](../2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation.md) (#9576) and the [Muse import contract](../2026-11-26T08-18-36Z_design_atlas_muse_import_contract_13607/note.md) (#13607). | Native children #18759 to #18768 (E1 to E10): eight closed, E6 (#18764) and E9 (#18767) open. Linked: #6023, #8622, #8626, #14162 closed; #9576 and #12304 open.                                         | Design done, most slices landed. Schedules stay gated on #7969; the gated decisions are in the Drew batch.                                                                |
| F   | #9098 economics (open)           | Measurement records, not a design: [composition report](../2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098/2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098.md), [cost bound](../2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098/2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098.md), [hydration bench](../2026-11-27T04-30-00Z_bench_atlas_hydration_9098/2026-11-27T04-30-00Z_bench_atlas_hydration_9098.md).                          | #13107 D1 hot-cache measurement (open).                                                                                                                                                                  | By the proto design, §F produces measurements for #9084 and never settles it. Remaining: #13107.                                                                          |
| G   | #9099 query-as-data (open)       | [Query-as-data design](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md) (#18605).                                                                                                                                                                                                                                                                                                                                                                                             | Native children #18607 to #18614 (G1 to G8): seven closed, G8 (#18614) open.                                                                                                                             | Design done. Implementation nearly complete; G8 is the last slice.                                                                                                        |
| H   | #9100 VFS (closed)               | [Workstream H design](../2026-11-24_design_atlas_vfs_workstream_h_9100.md) with slices [H1](../2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/note.md), [H2](../2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md), [H3](../2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md), [H4](../2026-11-24_design_atlas_vfs_h4_offline_tier_14180.md).                                                                                      | Native children #18487 to #18490, all closed.                                                                                                                                                            | Design done. Implemented.                                                                                                                                                 |
| I   | #9101 worker instructions (open) | [Worker search instructions design](../2026-12-03T08-10-00Z_design_atlas_worker_search_instructions_9101/note.md): one canonical search section (r1), copied verbatim to every worker surface.                                                                                                                                                                                                                                                                                                | Native children #18936, #18938 to #18942 (I1 to I6): I1 (#18936) closed, I2 to I6 open, with dependency edges.                                                                                           | Design done. I1 (`fleet search` flags) landed; I2, the canonical section, comes next and the rollout slices follow it.                                                    |

## 3. What #9091 still needs

By acceptance box:

- **Box 2, versioned designs:** every workstream has one. A, B, C, D, E,
  G, H and I are done. F is measurement-only by design.
- **Box 3, implementation issues:** every designed workstream has them.
  I's slices are native children of #9101 (#18936, #18938 to #18942).
- **Box 4, open questions:** batched to Drew in one place: the
  [Drew batch](../2026-12-03T08-15-00Z_questions_atlas_v1_drew_batch_9091/note.md)
  holds proto §K's two starred questions, §E's gated switches and the one
  conditional question from §A, each with options, the owning design's
  recommendation and the default in effect. The other §K questions have
  owners recorded in their designs. The box closes as Drew answers.
- **Box 5:** this ledger is the running checklist. Update it as each
  workstream lands.

Next: Drew's answers to the batch. Box 1's reviewer pass is done
(section 1.1).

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
