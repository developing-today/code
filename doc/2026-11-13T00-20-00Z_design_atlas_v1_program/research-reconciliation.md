# Atlas v1 A–I — research and prior-art reconciliation (supplement)

**Status:** source-traceable supplement, 2026-12-04. It does not duplicate or
supersede the designs. It records what research/prior art each workstream
already owns (fold by precise link is enough — no `research.md` filename is
required), 2–3 real options, why the owning design's choice fits, what
evidence could reverse it, and recorded vs unrun facts. No measurements,
prices or limits are invented here.

## Owning sources (folded, not replaced)

| Workstream | Authoritative design/research used below                                                                                                                                                                                                                                                                                                                                             |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A          | [Search §0/§4–7](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md)                                                                                                                                                                                                                                                                                                        |
| B          | [Mesh](../2026-11-23T16-34-18Z_design_backup_mesh/note.md) and [measured #9094 study](../2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094/2026-11-24T17-45-00Z_research_opencode-db-backup-economics-9094.md)                                                                                                                                                         |
| C          | [Metadata doctrine](../2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md), fixtures and [code audit](metadata-gap-audit.md)                                                                                                                                                                                                                                               |
| D          | [Classification model](../2026-11-21T21-32-00Z_design_atlas_classification_model_v1.md)                                                                                                                                                                                                                                                                                              |
| E          | [Continuous ingestion](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md) and [sources inventory](../atlas-sources-inventory.md)                                                                                                                                                                                                                                |
| F          | [Composition census](../2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098/2026-11-25T11-33-10Z_report_atlas_embed_storage_composition_9098.md), [hydration contract](../2026-11-27T04-30-00Z_bench_atlas_hydration_9098/2026-11-27T04-30-00Z_bench_atlas_hydration_9098.md), [Part C fold](../2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md) |
| G          | [Query-as-data](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md)                                                                                                                                                                                                                                                                                                     |
| H          | [VFS evaluation](../2026-11-24_design_atlas_vfs_workstream_h_9100.md)                                                                                                                                                                                                                                                                                                                |
| I          | [Worker instructions](../2026-12-03T08-10-00Z_design_atlas_worker_search_instructions_9101/note.md)                                                                                                                                                                                                                                                                                  |

The [ledger §2.1](../living/atlas-v1-design-set-ledger.md#21-version-crosswalk-2026-12-04-reconciliation)
links V1 dated observations, V2 targets and already-owned later horizons.
The external sources below are mechanism precedents, not substitutes for
these workstream-specific evidence/measurement owners.

## A — search build-out, fan-out, benchmarks, cache, second embedder

- **Research:** #10157 second-embedder matrix (5 candidates, **closed, no
  winner**); design §4 benchmark protocol (frozen corpus digest, `golden-311`
  - held-out, 5 arms); ID/Atlas summit Part C #9133 `WorkloadSpec`.
- **Options:** monolith vs service fan-out vs Worker fan-out/hot-shard DO vs
  D1 (Vectorize/brute-force not comparable); indefinite DO cache vs
  watermark-bounded fresh/stale/fail-closed with `realtime`/`no_cache`; stay
  Snowflake vs add a second space fused by rank.
- **Why:** measurement decides serving shape; mixed-model avoids flag-day
  re-embed. **Reversal:** A6 recall@10/p95 loss → monolith stays; A7 needs
  read-only creds + cost cap. **Recorded:** flag/cache semantics.
  **Unrun:** A6 #18632 / A7 #18633 benchmarks (harness #18889 merged).

## B — backup mesh

- **Research:** #9094 measured OpenCode-DB study (churn, per-table growth,
  costed full/zstd/restic-delta; recommends restic backbone + daily zstd copy,
  rejects daily deltas under VACUUM INTO); design §§2–9 topology and 14-day
  cadence inside PITR.
- **Options:** full vs zstd vs restic-delta; stored mesh (R2↔laptop↔Drive) vs
  single-store export. **Why:** restic gives integrity/dedup; zstd copy is the
  fast restore; deltas don't amortize here. **Reversal:** layout change making
  deltas worthwhile, or lost restore parity. **Recorded:** #9094 numbers,
  topology. Implementation legs remain open (#13455–#13463, #14250/#14251).

## C — Metadata schema + evolution doctrine

- **Research/prior art:** PM §12 (#9060), #9073/#9074, fixture family
  #8525–#8528, #13527 conformance fixtures.
- **Options:** (1) versioned envelope + root `extras` for unknowns/type
  mismatch, registered lossless-only coercion and fail-closed safety enum
  (binding choice); (2) preserve unknown keys in place as the legacy PM
  parse/preserve path does, without claiming a canonical projection;
  (3) reject-on-mismatch or rewrite storage into parallel schemas. The
  settled doctrine is not reopened by comparing these mechanisms. Precedents: Avro
  reader/writer schema resolution, defaults and aliases; Protobuf unknown-field
  retention and `reserved` numbers. Sources: Avro 1.12 spec "Schema
  Resolution"/"Aliases"; protobuf.dev proto3 "Updating A Message Type"/"Unknown
  Fields". Format precedents, not measurements.
- **Why:** doctrine (old metadata valid indefinitely, no dual schema, unknowns
  preserved) matches both while keeping safety enum closed. **Reversal:** a
  need for field-number identity or wire compaction would be a new design, not
  an amendment. **Recorded:** doctrine + byte-round-trip fixtures. **Open:**
  Atlas projection reader for §7 slices 2/6 unbuilt (`executable:false`
  fixtures are the oracle) — a box-3 issue, not box 2.

## D — per-embed classification

- **Research:** #6037 boundary policy, #6035 span schema, #6048 Presidio,
  #6052 zones, #6059 secret embedder, #8479 remediation; 4 native children
  closed, #12406 open.
- **Options:** per-file vs per-embed; all-secret default vs fail-closed only
  for unclassified; surface-context filtering vs identity-only. **Why:**
  boundary-safe per-embed + final-output disclosure prevents leakage without
  over-locking. **Reversal:** a measured boundary/enforcement defect requires
  a safer classifier or coarser exclusion boundary; cost never licenses
  disclosure across a forbidden boundary. **Recorded:** design + slices;
  remediation is #12406.

## E — continuous ingestion

- **Research/prior art:** #6019 sweep operator set, #6028 delta-only, #7969
  runner (closed), sources inventory Groups 1–7; 10 native slices closed.
- **Options:** (1) hooks write content; (2) hooks nudge only, sweeps are the
  single write path and watermark owner (chosen); (3) poll-only. Outbox
  precedent (Debezium outbox-event-router: transactional outbox avoids
  dual-write inconsistency; at-least-once implies dedup) supports nudge +
  idempotent-land. Source: debezium.io outbox-event-router (mechanism).
- **Why:** one write path + cursor + promote watermark lets sweeps recover
  lost hints without creating a second writer. One-slot freshness is a target
  conditional on successful bounded sweeps, not an unconditional availability
  guarantee. **Reversal:** measured sweep lag/budget overruns require revised
  cadence or cursor strategy. **Recorded:** runner/adapters/watermark.
  **Unrun:** live schedule enabling requires the Q3 runner/config/registry/run
  evidence; it is not waiting for a person.

## F — embed-storage economics

- **Research:** composition census (measured 7.28 GB monolith, vector shadow
  ~6.0 GB), cost bound (1.278 GB raw-text ceiling, R2 arithmetic), synthetic
  hydration harness (shape/oracle only). Recorded V1 evidence.
- **Options:** content-in-Turso vs hash+reference to R2 vs hot-cache hybrid;
  #9084 owns reference-vs-copy/GC (live issue closed; its owning design
  records the hybrid option); Part C #9134 owns hot-cache, #9135 placement.
  This Atlas mill supplies measurements; it neither reopens nor settles
  #9084's decision or migration authority.
- **Why:** F supplies dated numbers to #9084/Part C and must not pick a
  winner. **Reversal:** the live run moving the break-even informs #9084's
  owners. **Unrun:** live Turso/R2 hydration/cost measurement (#13107 venue +
  creds); only synthetic evidence.

## G — query-as-data

- **Research/prior art:** #8245 `atlas-query-trace/v1`, #8246, #7647 embedder
  identity, #6027 trace persistence, retained-history #9140; G7 report. All 8
  slices closed.
- **Options:** overwrite trace vs additive provenance keys (chosen); serving
  cache as archive vs distinct `query-archive` class (chosen); sync vs async
  FTS-only embeds. **Why:** additive keeps old records valid; archive separate
  from cache allows cross-time diffs. **Reversal:** growth math forcing
  compaction (§G recommends lossless consecutive-result compaction; Q1 keeps
  the current operational default retain-all/uncompacted until its own
  evidence-gated slice). **Recorded:** design + measurements; slices closed.

## H — virtual filesystem

- **Research/prior art:** #9115 location backend, #9084 (**closed**, hybrid),
  #3125 provenance registry, Basin GA 2026-10-01 design-checked pricing,
  Parquet/Iceberg evaluation.
- **Options:** Turso aggregated tables (serving) vs Parquet snapshots (cold
  interchange) vs Basin (opt-in analytics) — hybrid verdict. Git
  content-addressable object store (same bytes → one object, paths separate)
  is the direct precedent. Source: git-scm "Git Internals — Git Objects".
- **Why:** point-lookup query shapes and incremental updates favor the
  transactional index. The owning design's recorded Basin scan-minimum cost
  comparison motivates analytics-only use; this supplement supplies no new
  vendor-limit verification or measured latency. One upload + N locations
  matches content addressing. **Reversal:** measured scan-heavy query shapes
  or update cost breaking incremental writes.
  **Recorded:** design + 4 closed slices; no live Basin run claimed.

## I — worker instructions rollout

- **Research/prior art:** proto §I, A §5.3 flag surface, D disclosure
  contexts, G provenance, `/ask` #18557; all 6 slices closed.
- **Options:** link canonical section vs copy verbatim with revision marker +
  drift grep (chosen); one shared file vs per-surface edits. **Why:** runbooks/
  job bodies run where the repo may not be checked out, so a link cannot be
  kept; marker + grep makes drift mechanical. **Reversal:** a surface gaining
  live repo access could switch to a link. **Recorded:** canonical r1 +
  readbacks; implementation closed.

## External sources (4, focused)

1. Avro 1.12 spec — Schema Resolution/Aliases/defaults:
   https://avro.apache.org/docs/1.12.0/specification/
2. Protobuf proto3 — Updating a Message Type/Unknown Fields/reserved:
   https://protobuf.dev/programming-guides/proto3/
3. Debezium Outbox Event Router — outbox/at-least-once/dedup:
   https://debezium.io/documentation/reference/stable/transformations/outbox-event-router.html
4. Git Internals — Git Objects (content-addressed store):
   https://git-scm.com/book/en/v2/Git-Internals-Git-Objects

Mechanism/format precedents only — not Atlas measurements or vendor
performance claims. No limits or prices asserted beyond recorded designs.
