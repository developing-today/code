---
created: 2026-12-02
last-modified: 2026-12-02
revision: 2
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

The remaining work on box 1 is a fresh reviewer pass that reads the design
set against §J, as the queue task's test asks. That pass belongs after the
missing designs in section 3 have landed.

## 2. Workstream ledger

States were read from the GitHub REST API on 2026-12-02.

| §   | Workstream issue                 | Versioned design on `main`                                                                                                                                                                                                                                                                                                                                                                                                                                           | Implementation issues                                                                                                                                                                                   | Status for #9091                                                                                         |
| --- | -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| A   | #9092 search v1 (open)           | None for the workstream itself. Pieces sit in the ID/Atlas summit [Part C](../2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md), which defers search and shard decisions back to #9092, and in the [D1 tenant hot cache](../2026-11-23T08-06-00Z_design_atlas_d1_tenant_hot_cache/2026-11-23T08-06-00Z_design_atlas_d1_tenant_hot_cache.md) (#9134).                                                                                           | Linked, not native children: #10154 cache epoch (open), #10166 bounded Worker cache (open), #9133 benchmark harness (open), #10157 second embedder evaluation (closed). #9092 has no native sub-issues. | Missing: a versioned §A design covering fan-out, shard benchmark oracle, cache policy and query planner. |
| B   | #9093 backup mesh (open)         | [Backup mesh design](../2026-11-23T16-34-18Z_design_backup_mesh/note.md), with the [#9094 research](../2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094/2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094.md) folded in.                                                                                                                                                                                                                | #13455, #13456, #13457, #13458, #13461, #13463, #14250, #14251 open; #13459, #13462, #14247, #17628, #17643 closed. Linked, not native children.                                                        | Design done. Implementation under way.                                                                   |
| C   | #9095 Metadata (open)            | [Metadata schema v1 and evolution doctrine](../2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md).                                                                                                                                                                                                                                                                                                                                                        | #9073, #9074 (PM side), #14177 and #18487 (VFS profile) closed. #9095 stays open on purpose as the parking lot for breaking changes.                                                                    | Design done. Atlas corpus producers adopting it are not yet filed as their own issues.                   |
| D   | #9096 classification (closed)    | [Classification model v1](../2026-11-21T21-32-00Z_design_atlas_classification_model_v1.md).                                                                                                                                                                                                                                                                                                                                                                          | #12402, #12403, #12404, #12405, all closed, native children.                                                                                                                                            | Done.                                                                                                    |
| E   | #9097 ingestion (open)           | No workstream-level design. Inputs on `main`: the [sources inventory](../atlas-sources-inventory.md) (#9097 acceptance item 1), the [C8 report-ingestion design](../2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation/2026-11-22T01-48-21Z_design_c8_atlas_ingestion_investigation.md) (#9576) and the [Muse import contract](../2026-11-26T08-18-36Z_design_atlas_muse_import_contract_13607/note.md) (#13607).                                          | #13607, #13559, #14128, #14162 closed. #5670 and #9576 open. #9097 has no native sub-issues.                                                                                                            | Missing: a versioned §E design that turns the inventory into per-source ingest legs.                     |
| F   | #9098 economics (open)           | Measurement records, not a design: [composition report](../2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098/2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098.md), [cost bound](../2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098/2026-11-26T23-53-00Z_report_atlas_storage_cost_bound_9098.md), [hydration bench](../2026-11-27T04-30-00Z_bench_atlas_hydration_9098/2026-11-27T04-30-00Z_bench_atlas_hydration_9098.md). | #13107 D1 hot-cache measurement (open).                                                                                                                                                                 | By the proto design, §F produces measurements for #9084 and never settles it. Remaining: #13107.         |
| G   | #9099 query-as-data (open)       | [Query-as-data design](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md) (#18605).                                                                                                                                                                                                                                                                                                                                                                    | Native children #18607 to #18614 (G1 to G8), all open.                                                                                                                                                  | Design done. Implementation not started; G7 measurement can go first.                                    |
| H   | #9100 VFS (closed)               | [Workstream H design](../2026-11-24_design_atlas_vfs_workstream_h_9100.md) with slices [H1](../2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/note.md), [H2](../2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md), [H3](../2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md), [H4](../2026-11-24_design_atlas_vfs_h4_offline_tier_14180.md).                                                             | Native children #18487, #18488 closed; #18489, #18490 open.                                                                                                                                             | Design done. Implementation under way.                                                                   |
| I   | #9101 worker instructions (open) | None.                                                                                                                                                                                                                                                                                                                                                                                                                                                                | None filed.                                                                                                                                                                                             | Missing: the §I design (or an amendment to the runbooks) and its rollout issues.                         |

## 3. What #9091 still needs

By acceptance box:

- **Box 2, versioned designs:** three workstreams still have none: A
  (#9092), E (#9097) and I (#9101). B, C, D, G and H are done. F is
  measurement-only by design.
- **Box 3, implementation issues:** I has none filed. A and E have related
  issues, but none are native children of the workstream issue.
- **Box 4, open questions:** proto §K's starred questions are not yet
  batched to Drew in one place. That batch should come after the four
  missing designs, so each question carries the design's recommendation.
- **Box 5:** this ledger is the running checklist. Update it as each
  workstream lands.

Suggested order: A next. #9101 says the §I section is written only after
§A's v1 flags and semantics are final, so I waits on A. E is independent
and can run beside A.

## Change log

- r1 (2026-12-02): First ledger. Statement inventory rechecked with zero
  unmapped statements. Workstreams A to I mapped to their designs on `main`
  and their implementation issues, with the four missing designs named.
- r2 (2026-12-02): §G designed (#18605) and its slices filed as #18607 to
  #18614.
