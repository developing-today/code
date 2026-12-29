# Research-Inventory Triage -- Store & Data Part 6: Blob Migration Scheduler, Witness-Handover Gossip, and Offline Archive Verifier

- **Snapshot commit**: `387f94106af4a7fecfc58a5b54d95f7802ff4b90`
- **Generated (UTC)**: `2026-12-29T02:29:00Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Continuation note**: Published under `20788-b11` (`offset-producer-seat`) following `#20793` exhaustion (`FOCUS-EXHAUSTED.md`).
- **Scope**: 3 previously untriaged `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0685`, `IDEA-0686`, `IDEA-0687`).
- **Dedupe evidence**: Checked open GitHub issues via:
  - `repo:developing-today/code is:issue is:open IDEA-0685 OR PartitionGcBarrier OR BlobMigrationStore` (found `#27653`)
  - `repo:developing-today/code is:issue is:open IDEA-0686 OR WitnessHandoverCheckpoint OR JournalForkResolution` (found `#27653`, `#22996`, `#27650`, `#27644`)
  - `repo:developing-today/code is:issue is:open IDEA-0687 OR PrefixPruneTombstone OR BlobLineageKind` (found `#27653`, `#22996`, `#27650`)
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (3 Entries)

| Entry ID    | Tier | Disposition                                                                            | Target Packet / Existing Issue / Reason                                                                                                                                                                                                                                                                          |
| ----------- | ---- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0685` | 2    | **Deduped -> `#27653`; backfill `idea-inventory.toml`**                                | Umbrella issue `#27653` already tracks the autonomous blob re-encryption, residency migration, and partition-aware GC operational scheduler over `BlobMigrationStore` and `PartitionGcBarrier`. `idea-inventory.toml` still lists `status = "recorded"` with no `issues` link.                                   |
| `IDEA-0686` | 3    | **Deduped -> `#27653` (secondary `#22996`, `#27650`); backfill `idea-inventory.toml`** | Umbrella issue `#27653` tracks network-synced witness-handover gossip and guided TUI/Web fork-recovery UX; `#22996` covers journal witness-set handover checkpoints, prefix-pruning tombstones, and fork-proof reconciliation UX. `idea-inventory.toml` still lists `status = "recorded"` with no `issues` link. |
| `IDEA-0687` | 2    | **Deduped -> `#27653` (secondary `#22996`); backfill `idea-inventory.toml`**           | Umbrella issue `#27653` tracks the offline multi-year archive verifier unifying `PrefixPruneTombstone`, `BlobLineageKind::Succeeds` chains, and `IDBUNDLE/2`. `idea-inventory.toml` still lists `status = "recorded"` with no `issues` link.                                                                     |

## 2. Dedupe & Link-Backfill Records

### Entry `IDEA-0685`: Autonomous blob re-encryption, residency migration, and partition-aware GC operational scheduler

- **Surviving GitHub issue (do NOT file duplicate)**: `#27653`
- **Recommended `pkgs/id/book/research/idea-inventory.toml` backfill**: `status = "open-issue"`, `issues = [27653]`.
- **Grounded source pointers**:
  - `pkgs/id/book/research/research-reflection-memo.md`
  - `pkgs/id/crates/id-store/src/blob_migration/mod.rs`
  - `pkgs/id/crates/id-store/src/graph_gc.rs`
- **Dependencies / Unblocks**: Depends on `IDEA-0519`, `IDEA-0654`; unblocks `IDEA-0633`, `IDEA-0637`.
- **Child decomposition sketch (only if `#27653` is split)**:
  1. Build a rate-limited, resumable operational scheduler over `BlobMigrationStore` and `PartitionGcBarrier`.
  2. Execute bulk tenant AEAD key-epoch rotations, dedup-tier promotions, residency-scope transitions, and peer-frontier-gated GC sweeps with live partition heartbeats and signed `ResidencyWaiver` audit trails.

### Entry `IDEA-0686`: Network-synced witness-handover gossip, fork-resolution propagation, and guided TUI/Web fork-recovery UX

- **Surviving GitHub issues (do NOT file duplicate)**: `#27653`, `#22996` (related research `#27650`)
- **Recommended `pkgs/id/book/research/idea-inventory.toml` backfill**: `status = "open-issue"`, `issues = [27653, 22996]`.
- **Grounded source pointers**:
  - `pkgs/id/book/research/research-reflection-memo.md`
  - `pkgs/id/crates/id-core/src/graph/journal_handover/mod.rs`
  - `pkgs/id/crates/id-core/src/graph/journal_reconcile/mod.rs`
  - `pkgs/id/crates/id-cli/src/commands/graph_journal.rs`
- **Dependencies**: `IDEA-0655`, `IDEA-0656`.
- **Child decomposition sketch (only if `#27653` is split)**:
  1. Propagate `WitnessHandoverCheckpoint`, `PrefixPruneTombstone`, `WriterKeyFence`, and `JournalForkResolution` records over `/id-sync/1`.
  2. Expose `cmd_graph_journal` in the top-level `id` CLI parser and wire guided side-by-side fork reconciliation in the TUI and web shells.

### Entry `IDEA-0687`: Offline multi-year archive verifier unifying `PrefixPruneTombstone`, `BlobLineageKind::Succeeds` chains, and `IDBUNDLE/2`

- **Surviving GitHub issues (do NOT file duplicate)**: `#27653` (related `#22996`)
- **Recommended `pkgs/id/book/research/idea-inventory.toml` backfill**: `status = "open-issue"`, `issues = [27653]`.
- **Grounded source pointers**:
  - `pkgs/id/book/research/research-reflection-memo.md`
  - `pkgs/id/crates/id-core/src/graph/blob_migration/records.rs`
  - `pkgs/id/crates/id-core/src/graph/journal_handover/verify.rs`
  - `pkgs/id/crates/id-caps/src/session_synth/manifest.rs`
- **Dependencies / Unblocks**: Depends on `IDEA-0647`, `IDEA-0654`, `IDEA-0655`; unblocks `IDEA-0633`.
- **Child decomposition sketch (only if `#27653` is split)**:
  1. Build a single offline archive verification pipeline chaining `JournalGenesis` through multi-epoch `WitnessHandoverCheckpoint` and `PrefixPruneTombstone` records.
  2. Verify `BlobMigrationReceipt` `id/succeeds` lineage across retired AEAD epochs and validate pinned `WorldPreflightManifest` digests inside self-contained `IDBUNDLE/2` or Parquet archives without contacting any original host.
