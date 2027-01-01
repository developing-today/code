# Research-Inventory Triage — Identity Part 4: Runtime, Storage, & Operational Misc

- **Snapshot commit**: `3596b36745afc661cf0b488ede2f73bf0546997c`
- **Generated (UTC)**: `2026-12-09T19:58:24Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 9 un-issued `identity` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0010`, `IDEA-0118`, `IDEA-0121`, `IDEA-0127`, `IDEA-0131`, `IDEA-0136`, `IDEA-0145`, `IDEA-0148`, `IDEA-0149`).
- **Dedupe evidence**: Checked checked-in `pkgs/id/crates/` workspace layout, `pkgs/id/hosted-worker/src/storage-contract.ts`, and open issues (`#20627`, `#19977`, `#15538`, `#5955`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `511eef6fc3`)**: Multiple items triaged above have landed or partially landed on `main`:
>
> - **Packet I4-A (`IDEA-0010`, `#22064` / `#5955`, `partially-landed`)**: `pkgs/id/crates/id-worlds/src/program_bundle.rs` (2,492 lines) pins the guest/library profile and channel identity (`PLAZA_ABI_FAMILY`, `PLAZA_ABI_VERSION`, `PLAZA_COMPILER_DIALECT`, `PLAZA_COMPILER_DIALECT_VERSION`, `PLAZA_STATE_CODEC`, `PLAZA_STATE_CODEC_VERSION`, `Viewer`, `ProgramIdentity`, `same_channel`, `BUNDLE_MAGIC`, `MAX_MANIFEST_BYTES`, `MAX_LINEAGE_DEPTH`), and `pkgs/id/crates/id-worlds/src/sandbox.rs` (6,782 lines) enforces profile compatibility and refusal semantics (`AbiRefusal`, `GuestProfileRefusal`, `GuestCall`, `CallStats`, `CallMetrics`, `RuntimeProfile`, `StrictPins`, `Sandbox`, `compile`, `compile_with_profile`, `runtime_profile`, `instantiate`, `WorldInstance`, `HibernationRefusalReason`, `HibernationRefusal`).
> - **Packet I4-D (`IDEA-0118`, `#22177` / PR `#22578`, `landed`)**: BagIt export wrapper and fixity verification preserving internal BLAKE3 media identity landed in `pkgs/id/crates/id-store/src/node_backup/archive.rs` (909 lines; `create_node_backup`, `verify_node_backup`, `verify_node_backup_with_bagit`, `restore_node_backup`), `pkgs/id/crates/id-store/src/node_backup/tests.rs` (439 lines), `pkgs/id/crates/id-cli/src/commands/backup.rs` (604 lines), and `pkgs/id/tests/persistence_replays_backup.rs` (770 lines).
> - **Packet I4-C (`IDEA-0145`, `#22209`, `partially-landed`)**: Restore-seam per-world memory budget charging and refusal (`WorldMemoryBudget`) landed in `pkgs/id/crates/id-caps/src/world_limits.rs` (935 lines) and is charged in `pkgs/id/crates/id-worlds/src/world/core.rs` (2,575 lines; `WorldCore`); runtime growth, program reservations, host-wide accounting, and `IDEA-0127` four-signal monitoring remain open.
> - **Inventories & schema read-projections**: `IDEA-0136` (`#22200`) is `partially-landed` (static REPL dispatch ledger landed; non-worker web routes, Rust public types, CLI flags, and physical-device matrix remain open). Packet I4-B (`IDEA-0148`, `#22214`) remains `open-issue`, with foundational lens-migration primitives in `pkgs/id/crates/id-core/src/graph/lens_migration.rs` (415 lines; `MAX_RECORD_BYTES`, `LensRecordError`, `RoutedWrite`, `LensMigration`) and `pkgs/id/tests/spec_table_lens_migration.rs` (85 lines).

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                                              | Target Packet / Existing Issue / Reason                                                                                                                                                                              |
| ----------- | ---- | -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0010` | 1    | **Clustered -> Packet I4-A**                             | Pin the guest/library profile (`#5955`: ABI, compiler dialect, app identity, state codec with refusal on incompatible change).                                                                                       |
| `IDEA-0118` | 3    | **Clustered -> Packet I4-D**                             | BagIt export wrapper test preserving BLAKE3 media identity inside SHA-256/512 BagIt fixity manifests.                                                                                                                |
| `IDEA-0121` | 3    | **Superseded / already landed**                          | `pkgs/id` is already split into `id-core`, `id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`, `id-worlds`, `id-directory`, `id-web`, `id-cli` behind the root facade. Mark landed in `idea-inventory.toml`. |
| `IDEA-0127` | 3    | **Clustered -> Packet I4-C**                             | Four-signal operational monitoring (latency, traffic, errors, saturation) at three boundaries without PII/identity leakage.                                                                                          |
| `IDEA-0131` | 3    | **Deduped -> open `#20627`**                             | Journaled region-seam handoff for worlds overlaps `#20627` (`hosted worlds v3 R1 — live world migration between hosts`).                                                                                             |
| `IDEA-0136` | 3    | **Flagged: partially superseded by `#20791` / `#17321`** | Missing inventories (web routes, CLI flags, Rust public types, physical-device matrix); ingress/web routes are now audited in `#20791`, and remaining CLI/device ledgers are housekeeping.                           |
| `IDEA-0145` | 3    | **Clustered -> Packet I4-C**                             | Per-world memory budget and many-world scale accounting with refusal/recovery semantics (complements `#19977`).                                                                                                      |
| `IDEA-0148` | 3    | **Clustered -> Packet I4-B**                             | Cambria-style deterministic schema migration as read projection (preserving unedited extension fields).                                                                                                              |
| `IDEA-0149` | 3    | **Superseded (largely landed) / `#15538`**               | Serverless storage contracts (`journal`, `world state`, `indexes`, `#5863`) are implemented in `pkgs/id/hosted-worker/src/storage-contract.ts` and D1 rehoming is tracked in `#15538`.                               |

## 2. Issue-Ready Packets

### Packet I4-A: Pin guest/library execution profile (`#5955`)

- **Proposed title**: `impl(id-worlds): pin guest/library profile (ABI, compiler dialect, app identity, state codec) with incompatibility refusal`
- **Covers**: `IDEA-0010`
- **Problem statement**: Executing and replaying guest programs (starting with the counter guest) requires a named pinned profile of ABI, compiler dialect, app identity, and state codec so incompatible changes fail closed rather than corrupting replayed state.
- **Dedupe evidence**: `#5955` is the umbrella worlds design program; no open issue pins the concrete guest profile and incompatibility refusal test.
- **Acceptance sketch**:
  1. Define a versioned `GuestProfile` struct recorded alongside installed guest artifacts.
  2. Add replay tests proving execution succeeds under the pinned profile and fails closed on ABI/codec mismatch.

### Packet I4-B: Cambria-style deterministic schema migration as read projection

- **Proposed title**: `design(id-store): specify Cambria-style deterministic read-projection schema migrations preserving unknown extension fields`
- **Covers**: `IDEA-0148`
- **Problem statement**: Whole-record rewrites break decentralized/offline sync. Adopting deterministic read projections keyed by `(source_schema, dest_schema, transform_id)` lets readers project historical records while preserving unedited extension fields.
- **Dedupe evidence**: Checked open issues; no open issue covers Cambria-style read-projection schema migrations.
- **Acceptance sketch**:
  1. Define the bidirectional/read-projection transform trait and unknown-field preservation rules.
  2. Add round-trip tests proving unedited extension fields survive schema projection intact.

### Packet I4-C: Four-signal boundary telemetry and per-world memory budget accounting

- **Proposed title**: `feat(id-worlds): add privacy-safe four-signal boundary telemetry and per-world memory budget accounting`
- **Covers**: `IDEA-0127`, `IDEA-0145`
- **Problem statement**: Multi-tenant and many-world hosts need both four-signal operational metrics (latency, traffic, errors, saturation at local-view, frontier-reconciliation, and verified-restore boundaries without identity/PII labels) and per-world memory budget accounting with explicit refusal/recovery behavior.
- **Dedupe evidence**: `#19977` measures public world-month cost; no open issue implements four-signal privacy-safe boundary telemetry or per-world memory-budget refusal accounting.
- **Acceptance sketch**:
  1. Emit latency/traffic/error/saturation counters at the three boundaries with zero identity/tenant-name labels.
  2. Enforce per-world memory budgets with deterministic refusal and recovery tests under multi-world load.

### Packet I4-D: BagIt archival export wrapper conformance test

- **Proposed title**: `test(id): add BagIt export wrapper test verifying SHA-256/512 fixity alongside internal BLAKE3 media identity`
- **Covers**: `IDEA-0118`
- **Problem statement**: Archival portability requires verifying that a permitted ID snapshot can be wrapped in a standard BagIt package with SHA-256/512 fixity manifests while preserving internal BLAKE3 media identities unchanged.
- **Dedupe evidence**: Checked open issues; no open issue covers BagIt archival export verification.
- **Acceptance sketch**:
  1. Add a test generating a BagIt wrapper around a permitted snapshot and verifying both BagIt SHA-256/512 manifests and inner BLAKE3 hashes.
