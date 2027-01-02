# Research-Inventory Triage — Store & Data Part 2: Journals, Pruning, & Compaction

- **Snapshot commit**: `aadb96b5c734c840c4e6e09b444dee21c3342af9`
- **Generated (UTC)**: `2026-12-09T20:52:02Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `store-and-data` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0157`, `IDEA-0163`, `IDEA-0174`, `IDEA-0178`, `IDEA-0181`, `IDEA-0449`, `IDEA-0558`, `IDEA-0559`, `IDEA-0626`, `IDEA-0655`, `IDEA-0656`).
- **Dedupe evidence**: Checked live GitHub issues (`#21503`, closed `#21434`, `#2819`) and `pkgs/id/crates/id-store/src/` (`store_traits.rs:606`, `graph_journal_store.rs`), `pkgs/id/crates/id-core/src/graph/journal.rs`, `pkgs/id/crates/id-worlds/src/world_store.rs`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `511eef6fc3`)**: Major journal replay, handover, reconciliation, capture-bridge, and native-spill write-lease items triaged above have landed in `pkgs/id/`:
>
> - **`IDEA-0449` & `IDEA-0558` (Packet S2-B, `partially-landed`)**: Verified fast graph-journal replay landed across `pkgs/id/crates/id-core/src/graph/journal.rs` (3,129 lines), `pkgs/id/crates/id-core/src/graph/journal_batch.rs` (1,537 lines; weak-key-guarded `validate_ed25519_public_key`, `verify_ed25519_batch`, `open_entries_batch`, `open_checkpoints_batch`), and `pkgs/id/crates/id-store/src/graph_journal_store.rs` (2,870 lines; anti-spam composite indexing, checkpoint fast-resume, rollback pins, and $O(\log N)$ `skip_prev` bisection).
> - **`IDEA-0655` & `IDEA-0656` (Packet S2-C, `partially-landed`)**: Witness-set handover checkpoints, verifiable prefix-pruning tombstones, and operator fork-proof reconciliation landed in `pkgs/id/crates/id-core/src/graph/journal_handover/mod.rs` (and sibling modules, 4,660 lines total; `WitnessHandoverCheckpoint`, `verify_handover_chain`), `pkgs/id/crates/id-core/src/graph/journal_reconcile/mod.rs` (and sibling modules, 5,938 lines total; `ForkResolutionPolicy`, `inspect_fork`, `verify_fork_resolution`), `pkgs/id/crates/id-store/src/graph_journal_maintenance/mod.rs` (with `handover_prune.rs` and `reconcile_replay.rs`; `GraphJournalMaintenanceStore`), and `pkgs/id/crates/id-cli/src/commands/graph_journal.rs` (1,340 lines; `GraphJournalAction`, `cmd_graph_journal`).
> - **`IDEA-0559` (`#21503`)**: Flat-file high-frequency capture bridge landed in `pkgs/id/crates/id-worlds/src/capture_bridge.rs` (1,363 lines; `CaptureConfig`, `SegmentSealer`, `SegmentCommit`, `SealedSegment`).
> - **`IDEA-0174` (Packet S2-E, `#22241` / `#2819`, `landed`)**: Native-spill fenced write-lease gating and transfer enforcement landed in `pkgs/id/crates/id-worlds/src/world/spill_gate.rs` (787 lines; `SpillDeny`, `SpillDecision`, `evaluate_spill`, `dispatch_spill`), `pkgs/id/crates/id-worlds/src/world/spill_pool.rs` (1,385 lines; `SpillPool`), and `pkgs/id/crates/id-worlds/src/world/actor/lease.rs` (456 lines), with property coverage in `pkgs/id/crates/id-worlds/tests/xmod_20261223_151922_spill_cursor_gate_proptest.rs` (491 lines).
> - **Line drift & still open**: `prune_entries_tx` (`IDEA-0163`, `#22231`, Packet S2-D) sits at `pkgs/id/crates/id-store/src/store_traits.rs:610` (905 lines) and still returns `TraitStoreError::Unsupported` pending task 10. Packets S2-A (`IDEA-0157` `#22224`, `IDEA-0178` `#22245`, `IDEA-0626`) and S2-D (`IDEA-0163` `#22231`, `IDEA-0181` `#22248`) remain open.

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                                  |
| ----------- | ---- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0157` | 3    | **Clustered -> Packet S2-A** | Batched-append throughput vs ack latency benchmark on a deterministic 1,024-event stream with crash/reopen at ack boundary.                                              |
| `IDEA-0163` | 3    | **Clustered -> Packet S2-D** | `prune_entries_tx` unimplemented pending task-10 open design question (headers-only vs bodies-only, `store_traits.rs:606`).                                              |
| `IDEA-0174` | 3    | **Clustered -> Packet S2-E** | Native-spill fenced write-lease protocol (`#2819`) tracing delayed old-epoch completion, restart, and new-holder acceptance.                                             |
| `IDEA-0178` | 3    | **Clustered -> Packet S2-A** | Phase-isolated compaction RSS experiment (separate-process disk fixtures comparing peak RSS after open, restore, and replacement).                                       |
| `IDEA-0181` | 3    | **Clustered -> Packet S2-D** | Retention and pruning behind a causal-cut snapshot preserving causal past of open removals and open frontiers.                                                           |
| `IDEA-0449` | 3    | **Clustered -> Packet S2-B** | Graph-native journal contract (partially landed in `journal.rs` / `graph_journal_store.rs`; finish fast-replay/skip-link/anti-spam index).                               |
| `IDEA-0558` | 2    | **Clustered -> Packet S2-B** | Verified fast journal replay: `VerifyingKey::is_weak()`, `verify_batch/64..256`, signed `JournalCheckpoint` chains, power-of-2 `skip_prev`, anti-spam index.             |
| `IDEA-0559` | 3    | **Deduped -> open `#21503`** | Flat-file high-frequency capture to graph-journal batch-ingest bridge is verbatim `#21503`.                                                                              |
| `IDEA-0626` | 2    | **Clustered -> Packet S2-A** | Waiter-coalescing zero-loss group commit (replacing 5,180 us unbatched fsync) + O(1)-memory streaming `FileJournal` compaction (fixing +89.36 MiB 100k-entry RSS spike). |
| `IDEA-0655` | 2    | **Clustered -> Packet S2-C** | Journal checkpoint witness-set handover checkpoints and verifiable prefix-pruning tombstones without breaking `chain_acc_hash`.                                          |
| `IDEA-0656` | 3    | **Clustered -> Packet S2-C** | Operator-facing `JournalForkProof` reconciliation and branch-reintegration UX to cleanly unfreeze `JournalStatus::Forked`.                                               |

## 2. Issue-Ready Packets

### Packet S2-A: Waiter-coalescing zero-loss group commit, streaming compaction, and phase-isolated RSS harness

- **Proposed title**: `perf(id-worlds,id-store): implement waiter-coalescing zero-loss group commit, streaming FileJournal compaction, and phase-isolated RSS harness`
- **Covers**: `IDEA-0626`, `IDEA-0157`, `IDEA-0178`
- **Problem statement**: Per-world unbatched `fsync` (~193 appends/s) and loss-windowed `Batched` ack mode limit throughput and durability, while `FileJournal` compaction spikes RSS by +89.36 MiB at 100k entries; we also lack the deterministic 1,024-event crash/reopen ack benchmark and phase-isolated RSS harness to verify fixes.
- **Dedupe evidence**: Checked `#21434` (closed Windows `.compact.tmp` fix) and `#18847` (six-cliff load-test programme); no open issue implements waiter-coalescing group commit or O(1)-memory streaming `FileJournal` compaction.
- **Acceptance sketch**:
  1. Implement waiter-coalescing group-commit flusher acknowledging strictly post-`fdatasync` and O(1)-memory streaming `FileJournal` compaction.
  2. Add the 1,024-event crash/reopen benchmark and separate-process open/restore/replace peak-RSS measurement test.

### Packet S2-B: Verified fast graph-journal replay (batch verify, checkpoint chains, skip-links, anti-spam index)

- **Proposed title**: `feat(id-core,id-store): complete verified fast graph-journal replay (batch verify, checkpoint chains, skip-links, anti-spam index)`
- **Covers**: `IDEA-0558`, `IDEA-0449`
- **Problem statement**: While base `id.journal/v1` types exist in `journal.rs` and `graph_journal_store.rs`, cold replay and joins need `VerifyingKey::is_weak()` filtering, parallel `ed25519-dalek` `verify_batch/64..256`, chained signed `JournalCheckpoint` records (`<50 ms` `O(tail)` joins), power-of-2 `skip_prev` bisection links, and a `(journal_id, signer_key, prev_id, seq)` spam-immune index.
- **Dedupe evidence**: Checked open issues (`#21503` covers flat-file capture bridge, not fast journal replay/checkpoint chains).
- **Acceptance sketch**:
  1. Add weak-key rejection, `verify_batch` cold replay, signed `JournalCheckpoint` chaining, and `skip_prev` bisection in `id-core`/`id-store`.
  2. Add `(journal_id, signer_key, prev_id, seq)` index and verify `O(|WriterSet|)` lookup under spam injection.

### Packet S2-C: Journal witness-set handover checkpoints, prefix-pruning tombstones, and fork-proof reconciliation UX

- **Proposed title**: `feat(id-core,id-store): add journal witness-set handover checkpoints, prefix-pruning tombstones, and fork-proof reconciliation UX`
- **Covers**: `IDEA-0655`, `IDEA-0656`
- **Problem statement**: Multi-year journals cannot rotate `CheckpointTrustPolicy` witness keys or compact pre-checkpoint entries to cold storage without breaking `chain_acc_hash` verification, and operators lack a deterministic reconciliation workflow over `JournalForkProof` to inspect equivocations, fence the writer key, and unfreeze `JournalStatus::Forked`.
- **Dedupe evidence**: Checked open issues; neither witness-set handover checkpoints nor operator fork-proof reconciliation UX is filed.
- **Acceptance sketch**:
  1. Implement signed witness-set handover checkpoints and verifiable prefix-pruning tombstones preserving `chain_acc_hash` continuity.
  2. Add operator CLI/API fork-proof inspection, writer-key fencing, and signed resolution successor to unfreeze forked journals.

### Packet S2-D: Resolve `prune_entries_tx` semantics and causal-cut snapshot retention

- **Proposed title**: `design(id-store): resolve prune_entries_tx headers-vs-bodies semantics and enforce causal-cut snapshot retention`
- **Covers**: `IDEA-0163`, `IDEA-0181`
- **Problem statement**: `prune_entries_tx` (`store_traits.rs:606`) remains unimplemented pending the task-10 decision (remove whole events vs bodies only), and event pruning must only occur behind a causal-cut snapshot preserving the causal past of open removals and open frontiers.
- **Dedupe evidence**: Checked open `id-store` issues; no active issue resolves `store_traits.rs:606` or causal-cut retention rules.
- **Acceptance sketch**:
  1. Decide and document headers-only vs bodies-only pruning semantics behind a causal-cut snapshot.
  2. Implement `prune_entries_tx` with negative tests proving events in the causal past of open removals/frontiers are never pruned.

### Packet S2-E: Native-spill fenced write-lease protocol (`#2819`) verification

- **Proposed title**: `feat(id-store): verify native-spill fenced write-lease transfer and delayed old-epoch commit guard (#2819)`
- **Covers**: `IDEA-0174`
- **Problem statement**: Fenced write-lease transfers need an explicit commit-guard trace proving delayed old-epoch completions are rejected across restart and new-holder acceptance against one accepted journal head.
- **Dedupe evidence**: Checked open issues; `#21470` covers general `id-lease`, not the `#2819` native-spill write-lease commit-guard trace.
- **Acceptance sketch**:
  1. Add deterministic fault-injection tests for delayed old-epoch writes, mid-transfer restarts, and new-holder acceptance.

## Fleet Schedule & CI Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 6 PM-stack process intervals L908–L979, 17 entries; Surface 4 GitHub Actions schedules L768–L887 matching 105/106 top-level `on.schedule` workflows across 201 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).
