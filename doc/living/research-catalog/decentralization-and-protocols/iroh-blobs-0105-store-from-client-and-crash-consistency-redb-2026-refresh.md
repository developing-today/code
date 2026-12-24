# `iroh-blobs` `0.104.1`–`0.105.0` (Nov 2026 Refresh): `Store::from_client`, `CrashConsistency` & `irpc 1.0`

- **Slug**: `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: `iroh-blobs 0.105` `CrashConsistency` & Custom `Store::from_client` for `id`](./iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter.md)
  - [Iroh 1.0 & `iroh-blobs` 0.90 to 1.0: `irpc`, Connection Pool & Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [NATS 2.15 JetStream Object Store vs. `iroh-blobs 0.105` Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
  - [Bao-Tree 16 KiB Outboard Bitfields & Willow25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)

## Executive Summary

**`iroh-blobs 0.105.0`** (released November 13, 2026, following `0.104.1` on November 4, 2026) represents a major architectural hardening release for `n0-computer/iroh-blobs` ([iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)). Four verified changes reshape how `id`, `Fleet`, and Nix-backed blob stores should embed it:

1. **Custom Pluggable Backends (`Store::from_client`, `#259`) + `irpc 1.0` (`#335`)**: `0.105.0` upgrades to **`irpc 1.0`** and exposes `Store::from_client`, allowing applications to back `iroh-blobs` with custom `irpc` store implementations (e.g., object storage, Cloudflare R2, or custom `redb`/SQLite layers) without forking the filesystem store.
2. **Explicit `CrashConsistency` Modes (`#351`, `#352`, `#353`, `#354`)**: `fs-store` now distinguishes **`CrashConsistency::ProcessCrash`** (detects and recovers from OS/process crashes without paying per-file `fsync` on every data write) from **`CrashConsistency::PowerLoss`** (syncs data files before recording completion). `0.105.0` also fixes a durability race by syncing imported blobs before marking them complete (`#351`) and writes in-memory sizes into chunk-group slots (`#354`).
3. **Protocol State Machines (`proto::rules`, `#342`), Streaming Tag Listings (`#344`), & GC TOCTOU Fixes (`0.104.1` `#240`, `#248`, `#324`)**: Adds formal state-machine rule checking on protocol streams, streams tag/temp-tag listings instead of buffering all tags in memory, and resolves two subtle GC race bugs (mark-phase enumeration TOCTOU `#248` and capturing the protect set _after_ mark `#240`).
4. **Supply-Chain Floor Warning (`iroh 1.4.1` Pin)**: `0.104.1` bumped `iroh` to `1.4.1` (`#318`); downstream consumers MUST override/resolve `iroh >= 1.4.2` in `Cargo.lock` to pick up the `GHSA-9cgq-f6jg-g7w6` relay WebSocket close DoS fix (tracked in `lane2-b059`).

## Architecture & Verified Changes (`0.104.1` → `0.105.0`)

### Storage Durability & `fs-store` Hardening

- **Durability Tiering**:
  - `CrashConsistency::ProcessCrash` (`#353`): Fast path for caches and rebuildable stores—skips per-blob data `fsync` (`#352`), relying on crash-detection and recovery on restart.
  - `CrashConsistency::PowerLoss` (`#352`, `#351`): Full durability path for authoritative local-first user stores—syncs imported blob data files before committing the complete metadata record.
- **Cross-Platform & Edge Fixes**:
  - Windows `TryReference` export across drives now falls back cleanly to copy (`#361`).
  - Incomplete imports no longer leak temp files (`#326`), and state transitions prune obsolete backing files (`#334`).
  - `ChunkRangesSeq::as_single` integer underflow fixed (`#356`).
  - Empty hash (`BLAKE3("")`) is now answered directly in the client rather than hitting the store (`#341`, breaking change).

### Browser/Wasm, Provider Events & GC Safety

- **Non-Blocking Browser Hashing (`#323`)**: `mem-store` no longer blocks the browser main thread while hashing imports in Wasm builds.
- **Provider Observability (`#271`, `#348`)**: Provider event masks are now consistent with observation disabled by default (`#271`), and push operations report their outcome back to the pusher (`#348`).
- **GC Correctness (`#240`, `#248`, `#324`, `#331`, `#340`)**: Eliminated TOCTOU races between mark enumeration and concurrent writes, ensured blobs written mid-GC are protected, stopped the GC background task from keeping dropped stores alive (`#331`), and fixed `gc_temp_to_named_handover` protect propagation (`#340`).

## Design Trade-Offs

| `fs-store` Mode / Backend                | Write Throughput                     | Power-Loss Safety                                                | Best Use Case in `developing-today/code`                    |
| ---------------------------------------- | ------------------------------------ | ---------------------------------------------------------------- | ----------------------------------------------------------- |
| `CrashConsistency::PowerLoss`            | Moderate (`fsync` per imported blob) | High (blob synced before complete mark)                          | Authoritative `id` user vaults & local-first documents      |
| `CrashConsistency::ProcessCrash`         | High (no per-file data `fsync`)      | Recovers cleanly from OS crash; recent un-flushed blobs may drop | Nix binary cache mirrors, `Fleet` ephemeral artifact caches |
| Custom `Store::from_client` (`irpc 1.0`) | Backend-dependent                    | Backend-dependent                                                | Bridging `id` blobs to Cloudflare R2 / S3 / custom `redb`   |

## Failure Modes & Mitigations

1. **Stale `iroh 1.4.1` Transitive Resolution**: Depending on `iroh-blobs 0.105.0` without explicitly constraining `iroh >= 1.4.2` leaves endpoints exposed to the malicious-relay WebSocket close wedge (`GHSA-9cgq-f6jg-g7w6`). Enforce `iroh >= 1.4.2` in workspace `Cargo.toml` and `deny.toml`.
2. **Breaking Upgrade Surface (`0.104` → `0.105`)**: Six breaking changes landed in `0.105.0` (`irpc 1.0`, `Store::from_client`, streaming tag listings, provider event masks off by default, `unstable-util` feature gating `rand` helpers, and client-side empty-hash answering). Audit any provider telemetry hooks that previously assumed observe-on-by-default.
3. **Power-Loss Data Loss Under Default Fast Mode**: Explicitly select `CrashConsistency::PowerLoss` for user-authored `id` blobs on mobile/laptop devices where sudden battery loss is common.

## Relevance to `developing-today/code` (`id`, `Fleet`, Nix, Cloudflare)

- **`id` Local-First Vaults**: Upgrade to `iroh-blobs 0.105.0` + `iroh >= 1.4.2`, configure `CrashConsistency::PowerLoss` for user vaults, and leverage streaming tag listings (`#344`) to avoid OOM under Android 17's `MemoryLimiter` when enumerating large tag sets.
- **Cloudflare / Nix Cache Bridging**: Use `Store::from_client` (`#259`) over `irpc 1.0` to prototype a read-through/write-through Nix NAR / R2 blob store with verified BLAKE3/Bao streaming.
- **Wasm Clients**: Benefit immediately from `0.104.1`'s non-blocking browser hashing (`#323`) and `non-Sync` `add_stream` support (`#333`).

## Epistemic Classification

- **Verified Facts**: Every PR number, commit SHA, release date (`0.104.1` Nov 4, 2026; `0.105.0` Nov 13, 2026), and breaking change directly verified from [n0-computer/iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md) and corroborated by downstream `Cargo.lock` (`iroh-blobs 0.105.0` in [nucleus](https://github.com/coproduct-opensource/nucleus/blob/main/Cargo.lock)).
- **Vendor / Maintainer Claims**: `CrashConsistency::ProcessCrash` vs. `PowerLoss` recovery guarantees are stated in upstream changelog entries and should be validated with fault-injection tests on target filesystems (APFS, ext4, F2FS).
- **Speculation / Open Questions**: Exact release date for `iroh-blobs 1.0.0` (following `irpc 1.0` and `iroh 1.4.x`).

## Primary Citations

- [CHANGELOG.md (`0.105.0` & `0.104.1`) — n0-computer/iroh-blobs (GitHub)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [Downstream `iroh-blobs 0.105.0` Lockfile Reference — coproduct-opensource/nucleus (GitHub)](https://github.com/coproduct-opensource/nucleus/blob/main/Cargo.lock)
- [Testing & Embedded `redb` Store Crates — Lib.rs](https://lib.rs/development-tools/testing)
