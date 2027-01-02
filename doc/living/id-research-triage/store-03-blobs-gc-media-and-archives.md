# Research-Inventory Triage — Store & Data Part 3: Blobs, GC, Media, & Archives

- **Snapshot commit**: `aadb96b5c734c840c4e6e09b444dee21c3342af9`
- **Generated (UTC)**: `2026-12-09T20:52:02Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 12 un-issued `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0164`, `IDEA-0169`, `IDEA-0175`, `IDEA-0185`, `IDEA-0450`, `IDEA-0560`, `IDEA-0563`, `IDEA-0564`, `IDEA-0565`, `IDEA-0643`, `IDEA-0647`, `IDEA-0654`).
- **Dedupe evidence**: Checked live GitHub issues (`#21506`, `#21512`, `#21516`, `#9935`) and `pkgs/id/crates/id-import-notion/src/comments.rs:25`, `pkgs/id/crates/id-store/src/blob_object_store.rs`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).
- **Schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (`## Fields` L54–L65; Surface 4 GitHub Actions `104/105` live `on.schedule` workflows across `201` workflow files verified at `d533079b6fa1` — heading still reads `98 entries`, and [`tofu-cloudflare.yml`](../../../.github/workflows/tofu-cloudflare.yml) `23 9 * * *` UTC is unregistered).

> **Status update (`2026-12-30`, verified at `b45fefb9a0`)**: Major archive, import, dedup, blob-migration, Notion attachment, hosted-GC, and cold-compactor items triaged above have landed or partially landed in `pkgs/id/`:
>
> - **`IDEA-0647`, `IDEA-0185`, & `IDEA-0175` (Packet S3-A — `landed`)**: Streaming `IDBUNDLE/2` reader/extractor and optional `BagIt` v1.0 companion emitter landed in `pkgs/id/crates/id-core/src/idbundle_v2.rs` (1,204 lines; `IdBundleV2Reader`, `#22035`); whole-node streaming online backup and atomic restore landed in `pkgs/id/crates/id-store/src/node_backup/mod.rs` (36 lines, `#22035`); and the old-bytes import contract landed in `pkgs/id/crates/id-sync/src/old_bytes.rs` (247 lines; `VerifiedRecord`, `DerivedView`, `OldBytesError`, `#22976`).
> - **`IDEA-0164` (Packet S3-D — `landed`, `#22232`)**: Notion comment attachment blob fetching landed in `pkgs/id/crates/id-import-notion/src/comments.rs` (854 lines; `convert_comments_with_attachments`, `CommentClaim`, `CommentAttachment`, `CommentConversion`), fetching each attachment's bytes through `FileFetcher` and recording either its content-addressed blob or its missing reason.
> - **`IDEA-0169`, `IDEA-0450`, `IDEA-0560`, & `IDEA-0654` (Packet S3-C — `partially-landed`)**: Zero-payload `id.blob/v1` graph objects landed in `pkgs/id/crates/id-core/src/graph/blob_object.rs` (2,004 lines) and `pkgs/id/crates/id-store/src/blob_object_store.rs` (1,937 lines); COAF-safe three-tier blob dedup scopes landed in `pkgs/id/crates/id-store/src/dedup_scope.rs` (750 lines; `DedupScope`, `ScopeSecret`, `SecretTable`, `#21506`); and authenticated AEAD re-encryption, dedup-tier promotion, and residency-scope migration (`id/succeeds`) landed in `pkgs/id/crates/id-core/src/graph/blob_migration/mod.rs` (544 lines, with `crypto.rs`, `exec.rs`, `key_material.rs`, `policy.rs`, `records.rs`) and `pkgs/id/crates/id-store/src/blob_migration/mod.rs` (1,083 lines; `BlobMigrationStore`). For `IDEA-0169` (`#22238`), client-encrypted blob reclamation on last reference (`#29524`) and per-shard plaintext holder ledgers + grace-period sweep (`#29536`) landed in `pkgs/id/hosted-worker/src/blob-holder.ts` (374 lines; `HOLDER_SHARD_HEX`, `holderShard`, `isValidHolderShard`), `pkgs/id/hosted-worker/src/blob-holder-backfill.ts` (361 lines; `HolderDriverEnv`, `HolderDriverLimits`), and `pkgs/id/hosted-worker/src/worker.ts` (864 lines; sweep stays in dry-run until an operator sets `BLOB_HOLDER_GC = "live"` after recorded backfill and two dry sweeps).
> - **`IDEA-0563` (`#21512`)**: Cold-history compaction planning first slice landed in `pkgs/id/crates/id-store/src/cold_compactor.rs` (1,425 lines; `ColdEvent`, `CompactionConfig`, `SubjectBloom`).
> - **Still open**: Packet S3-B (`IDEA-0643` `media.manifest/1` ABR manifests), operator promotion of hosted plaintext R2 GC (`BLOB_HOLDER_GC = "live"`, `IDEA-0169`), and remaining open slices of `IDEA-0450`, `IDEA-0560`, and `IDEA-0654`.

## 1. Entry Accounting Table (12 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                   |
| ----------- | ---- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0164` | 3    | **Clustered -> Packet S3-D** | Fetch Notion comment attachment blobs (`id-import-notion/src/comments.rs:25`).                                                                            |
| `IDEA-0169` | 3    | **Clustered -> Packet S3-C** | Hosted blob garbage collection of underlying R2 bytes (`#9935` family).                                                                                   |
| `IDEA-0175` | 3    | **Clustered -> Packet S3-A** | Old-bytes import contract: identify signed artifact input profile before interpreting fields, retain original bytes, derive upgraded views explicitly.    |
| `IDEA-0185` | 3    | **Clustered -> Packet S3-A** | Whole-node `id backup` / `id restore` verbs and hosted import/restore route.                                                                              |
| `IDEA-0450` | 3    | **Deduped -> open `#21506`** | First-class graph `BlobObject` (`id.blob/v1`) with content hash and typed lineage links is tracked in `#21506`.                                           |
| `IDEA-0560` | 3    | **Clustered -> Packet S3-C** | Three-tier blob deduplication policy (local BLAKE3, per-(tenant,jurisdiction) keyed-locator AEAD, opt-in public) + unified fenced physical GC activation. |
| `IDEA-0563` | 3    | **Deduped -> open `#21512`** | Tiered Parquet + Apache Iceberg cold-history compactor on `ObjectBucketPort` is verbatim `#21512`.                                                        |
| `IDEA-0564` | 3    | **Deduped -> open `#21512`** | SQLite-in-S3/R2 Litestream backup and read-only HTTP-VFS archive adapters are verbatim `#21512`.                                                          |
| `IDEA-0565` | 3    | **Deduped -> open `#21516`** | Refresh stale `research-media.md:11` ceiling finding & clarify `MediaStream` oversize abort semantics is verbatim `#21516`.                               |
| `IDEA-0643` | 2    | **Clustered -> Packet S3-B** | Chunked ABR streaming media manifests (`media.manifest/1`) over `bao-tree` and CMAF/fMP4 + capability-scoped WebVTT.                                      |
| `IDEA-0647` | 2    | **Clustered -> Packet S3-A** | Streaming `IDBUNDLE/2` (CARv2-class) binary whole-world archive format with trailing BLAKE3 offset index and optional BagIt wrapper.                      |
| `IDEA-0654` | 2    | **Clustered -> Packet S3-C** | Idempotent `BlobObjectV1` re-encryption, dedup-tier promotion, and residency-scope migration emitting `BlobLineageKind::Succeeds` without premature GC.   |

## 2. Issue-Ready Packets

### Packet S3-A: Streaming `IDBUNDLE/2` archive format, whole-node backup/restore verbs, and old-bytes import contract

- **Proposed title**: `feat(id-store,id-cli): build streaming IDBUNDLE/2 whole-world archive format, whole-node backup/restore verbs, and old-bytes import contract`
- **Covers**: `IDEA-0647`, `IDEA-0185`, `IDEA-0175`
- **Problem statement**: In-memory JSON `IDBUNDLE/1` cannot scale to whole-node backups or multi-GB worlds, there is no whole-node `id backup` / `id restore` verb or hosted import/restore route, and archive imports must identify signed input profiles before field interpretation while retaining original bytes.
- **Dedupe evidence**: Checked open issues (`#21512` covers Parquet/Litestream cold storage, not `IDBUNDLE/2` CARv2-class archives or whole-node backup/restore CLI verbs).
- **Acceptance sketch**:
  1. Define and implement streaming binary `IDBUNDLE/2` (causal-cut events, journals, checkpoints, Bao blobs, `.idpb` bundles, schema lenses, trailing BLAKE3 index, optional BagIt wrapper).
  2. Wire `id backup` / `id restore` and hosted `POST /v1/import` enforcing the old-bytes import contract with round-trip tests.

### Packet S3-B: Chunked ABR streaming media manifests (`media.manifest/1`) over `bao-tree` and CMAF/fMP4

- **Proposed title**: `feat(id-core,id-store): define chunked ABR media.manifest/1 over bao-tree and CMAF/fMP4 with capability-scoped WebVTT`
- **Covers**: `IDEA-0643`
- **Problem statement**: The 256 MiB single-blob ceiling prevents large video/audio streaming; `media.manifest/1` graph objects referencing deduplicated CMAF/fMP4 segments and capability-scoped WebVTT captions over `bao-tree` verified byte ranges are needed for HLS/DASH playback and peer swarm offload.
- **Dedupe evidence**: Checked `#21516` (covers `research-media.md:11` ceiling doc/oversize semantics) and `#21506` (`BlobObject` `id.blob/v1`); neither owns `media.manifest/1` ABR manifests.
- **Acceptance sketch**:
  1. Define signed `media.manifest/1` schema referencing CMAF/fMP4 `BlobObject` segments and capability-scoped WebVTT tracks.
  2. Add verified `bao-tree` byte-range reader and HLS/DASH playlist projection tests.

### Packet S3-C: Three-tier blob dedup policy, hosted R2 physical GC, and blob re-encryption/residency migration

- **Proposed title**: `feat(id-store): enforce three-tier blob dedup policy, activate hosted R2 physical GC, and add blob re-encryption/residency migration`
- **Covers**: `IDEA-0560`, `IDEA-0169`, `IDEA-0654`
- **Problem statement**: Hosted blob deletion drops references without reclaiming R2 bytes, shared buckets need strict per-(tenant,jurisdiction) keyed-locator AEAD dedup to block cross-tenant COAF oracles, and rotating `KeyedTenantAead`/`GroupE2ee` epochs or changing dedup/residency tiers needs an idempotent migration emitting `BlobLineageKind::Succeeds` edges without triggering premature GC.
- **Dedupe evidence**: `#21506` wires base `BlobObject` `id.blob/v1` and GC hooks, while `#9935` family hosted R2 physical GC activation, three-tier dedup isolation, and re-encryption/residency migration remain un-issued.
- **Acceptance sketch**:
  1. Enforce the three dedup scopes (local plaintext, per-(tenant,jurisdiction) keyed-locator AEAD, opt-in public) and activate fenced physical R2 deletion over `ReferenceIndex` + `GenerationAuthority`.
  2. Implement idempotent `BlobObjectV1` re-encryption and residency/dedup-tier migration emitting verified `id/succeeds` lineage edges.

### Packet S3-D: Fetch Notion comment attachment blobs

- **Proposed title**: `feat(id-import-notion): fetch and persist Notion comment attachment blobs`
- **Covers**: `IDEA-0164`
- **Problem statement**: `pkgs/id/crates/id-import-notion/src/comments.rs:25` names comment attachments as blob claims (§4) without fetching or storing the attachment bytes.
- **Dedupe evidence**: Checked open import issues; no open issue covers fetching Notion comment attachment blobs.
- **Acceptance sketch**:
  1. Fetch comment attachment blobs during Notion import, store them via the blob store, and bind content hashes to the comment claims.
