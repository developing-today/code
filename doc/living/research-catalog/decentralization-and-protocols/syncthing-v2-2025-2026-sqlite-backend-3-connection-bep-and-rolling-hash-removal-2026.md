# Syncthing `v2.0+` (2025–2026): SQLite Database Migration, 3-Connection BEP, Rolling-Hash Removal & Delete-Wins Conflicts

- **Slug**: `syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`syncthing-v2-3-conn-bep-vs-iroh-blobs-for-fleet-and-homelab-sync-starter.md`](./syncthing-v2-3-conn-bep-vs-iroh-blobs-for-fleet-and-homelab-sync-starter.md), [`negentropy-rbsr-set-reconciliation-nip77-rust-2026.md`](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Syncthing (`syncthing/syncthing`) is the benchmark open-source peer-to-peer continuous folder synchronization engine, built around its **Block Exchange Protocol (BEP)** over TLS/QUIC and community relays ([doxx.net P2P Protocol Comparison, Nov 2026](https://www.doxx.net/insight/peer-to-peer-file-sharing-protocol/)). The **`v2.0` release series** (shipped August 2025 and stabilized through 2026) delivered the largest architectural overhaul in Syncthing's history: replacing **LevelDB with SQLite** for index metadata, opening **3 parallel connections by default** between `v2` peers (1 dedicated to index metadata + 2 for data exchange), **removing rolling-hash shifted-data detection** after empirical evidence showed it rarely helped while slowing scans, introducing a **6-month tombstone retention window** (`--db-delete-retention-interval`), and allowing **deletes to win conflicts** by moving the losing file to a conflict copy ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/), [Syncthing 2.0.0-rc.16 Forum](https://forum.syncthing.net/t/syncthing-2-0-0-rc-16/24375)).

## Architecture & Protocol Changes in `v2.0+`

1. **Block Exchange Protocol (BEP) & Multi-Connection Multiplexing**:
   - Peers exchange folder index models listing each file's block sizes and hashes, then request only missing or outdated blocks ([doxx.net Nov 2026](https://www.doxx.net/insight/peer-to-peer-file-sharing-protocol/)).
   - Between `v2` devices, Syncthing now opens **3 connections by default**: 1 control/index metadata channel so heavy bulk block transfers on the 2 data connections cannot head-of-line block folder index updates ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/)).
2. **LevelDB → SQLite Index Migration**:
   - Replaced LevelDB with SQLite for maintainability and queryability; first launch performs a one-time migration that can be lengthy on very large folder indexes.
   - Tombstone garbage collection: deleted items are no longer stored forever—they are purged after **6 months** during periodic maintenance (every 8 hours, configurable down to a 24-hour minimum or `0` for infinite retention via `--db-delete-retention-interval`) ([Syncthing 2.0.0-rc.16 Forum](https://forum.syncthing.net/t/syncthing-2-0-0-rc-16/24375)).
3. **Rolling-Hash Removal & Delete-Wins Conflict Semantics**:
   - Dropped rolling-hash shifted-data detection because real-world workloads saw negligible deduplication benefit relative to CPU scanning cost.
   - Conflict resolution was updated so a deletion can now win over a concurrent edit, preserving the edited file as a conflict copy rather than silently resurrecting deleted files ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/)).
4. **Structured Logging & Modernized CLI**:
   - Switched to structured key-value logs with per-package log levels (`WARNING` inserted between `INFO` and `ERROR`), POSIX double-dash flags (`--home`), and environment-variable parity for all `serve` options.

## Design Trade-Offs & Failure Modes

| Dimension              | Syncthing `v2.0+` (BEP + SQLite)                                                                          | `iroh-blobs` (BLAKE3 Bao)                      | Trade-Off                                                                                             |
| :--------------------- | :-------------------------------------------------------------------------------------------------------- | :--------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| Scope                  | Continuous mutable directory sync + conflict copies                                                       | Immutable content-addressed blob transfer      | Syncthing handles real filesystem trees/mtimes; `iroh-blobs` excels at verifiable immutable artifacts |
| Database & portability | SQLite via `cgo` (dropped prebuilt binaries for `netbsd/*`, `illumos`, `solaris`, `ppc64`, `windows/arm`) | Pure-Rust `redb`/SQLite                        | SQLite improved index reliability at the cost of Go `cgo` cross-compilation portability               |
| Long-offline peers     | Deletes forgotten after 6 months by default                                                               | Immutable hashes never suffer tombstone expiry | Reconnecting a device offline >6 months can re-introduce deleted files unless retention is raised     |
| Shifted-byte dedup     | Removed in `v2.0` (fixed block boundaries only)                                                           | Fixed-chunk BLAKE3 Merkle tree                 | Faster scans, but prepending bytes to a huge uncompressed file re-transfers blocks                    |

### Key Failure Modes

- **6-Month Tombstone Expiry Resurrection**: Cold-backup laptops offline longer than `--db-delete-retention-interval` (default 6 months) can resurrect deleted files upon rejoining unless retention is set to `0` ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/)).
- **`cgo` Cross-Compilation Platform Loss**: Moving to SQLite led upstream to drop official prebuilt binaries for `dragonfly/amd64`, `illumos/amd64`, `solaris/amd64`, `linux/ppc64`, `netbsd/*`, `openbsd/386`, `openbsd/arm`, and `windows/arm` ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/)).
- **Lengthy First-Launch Migration**: Large existing LevelDB setups experience a one-time blocking migration to SQLite on upgrade to `v2.0`.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `v2.0.0` (Aug 2025) migrated from LevelDB to SQLite, removed rolling-hash shifted-data detection, defaulted to 3 connections (1 metadata + 2 data), added 6-month delete retention (8-hour maintenance cycle, 24h min), and introduced delete-wins conflict handling ([Syncthing 2.0 Release Notes](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/), [Syncthing Forum](https://forum.syncthing.net/t/syncthing-2-0-0-rc-16/24375)).
- **Gaps**:
  - Benchmark `v2` SQLite scan memory and 3-connection QUIC throughput on our homelab/NixOS nodes against `iroh-blobs`.

## Cross-Platform, Wasm & Android Implications

- Runs natively on Linux, macOS, Windows, and Android (via Syncthing-Fork / native Go builds), but is **not** a browser `wasm32` library—browser-native local-first sync requires `id`/Iroh/Evolu/Automerge.

## Relevance to `developing-today/code`

- **Protocol Lessons for `id` & `Fleet`**: Separating index/control metadata onto a dedicated connection (`1 metadata + 2 data`) prevents bulk blob sync from starving state-reconciliation messages, and Syncthing's empirical decision to drop rolling hashes validates fixed-chunk BLAKE3/Bao designs.
- **Next Action**: See starter comparison [`syncthing-v2-3-conn-bep-vs-iroh-blobs-for-fleet-and-homelab-sync-starter.md`](./syncthing-v2-3-conn-bep-vs-iroh-blobs-for-fleet-and-homelab-sync-starter.md).

## Primary Sources

- [Syncthing 2.0 Release Notes Summary (from `v2.0.0` tag, Aug 2025)](https://www.reddit.com/r/Syncthing/comments/1mokwb7/syncthing_20_released/)
- [Syncthing 2.0.0-rc.16 Technical Discussion — Syncthing Forum (May 2025)](https://forum.syncthing.net/t/syncthing-2-0-0-rc-16/24375)
- [Peer-to-Peer File-Sharing Protocols (BEP vs. BitTorrent) — doxx.net (Nov 9, 2026)](https://www.doxx.net/insight/peer-to-peer-file-sharing-protocol/)
