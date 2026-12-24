# Willow Protocol, Meadowcap Capabilities & Confidential 3D Range Sync

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Many peer-to-peer and local-first protocols rely on immutable append-only logs where deleting data is either impossible or requires tombstone accumulation forever. The **Willow Protocol** family takes a fundamentally different approach: it models peer-to-peer state as a mutable, 3-dimensional key-value store (**subspace**, **path**, **timestamp**) with true overwriting and prefix pruning, paired with **Willow Confidential Sync** (3D range-based set reconciliation that minimizes metadata leakage) and capability-based access control (**Meadowcap**).

## Verified Architecture & Protocol Components

### 1. 3D Data Model & Range Geometry

- **Three Dimensions**: Entries in a Willow namespace are addressed across `(subspace_id, path, timestamp)` rather than a single linear log index ([Observations on Storage and Range Reconciliation](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)).
- **True Overwrites & Deletion**: Newer timestamps on the same or prefix-enclosing paths supersede older entries, allowing peers to reclaim storage cleanly instead of retaining unbounded CRDT/log tombstones.
- **3D Range Language**: Because data is indexed across three orthogonal axes, peers can express partial sync subscriptions cleanly—for example, syncing only one user's subspace, one path prefix, and entries newer than a given timestamp.

### 2. Confidential Sync & 3D Range-Based Set Reconciliation

- **Set Reconciliation Over 3D Intersections**: [Willow Confidential Sync](https://willowprotocol.org/specs/confidential-sync/index.html) synchronizes overlapping areas of interest using **3D range-based set reconciliation**—recursively splitting 3D ranges and comparing compact fingerprints until peers identify exact missing entries without exchanging full key lists.
- **Privacy-Preserving Area Discovery**: Peers negotiate shared areas of interest without exposing unrelated namespaces, subspaces, or paths they hold locally.

### 3. Trade-Offs vs. Append-Only Log & CRDT Stacks

| Dimension                     | Willow Protocol Suite                                                 | Append-Only Log / Operation CRDTs ([p2panda (Starter Draft)](../protocols-standards/p2panda-bamboo-log-sync-capabilities.md)) |
| ----------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **Deletion & Pruning**        | First-class overwrites & prefix pruning                               | Tombstones or explicit log compaction/checkpointing                                                                           |
| **Partial Sync Granularity**  | Arbitrary 3D `(subspace, path, time)` boxes                           | Per-topic, per-author log, or document-level sync                                                                             |
| **Storage Engine Complexity** | Requires 3D range-aggregating index (monoid fingerprints over 3 axes) | Simple append-only log + causal DAG index                                                                                     |
| **Conflict Resolution**       | Last-writer-wins by `(timestamp, hash)` at entry granularity          | Fine-grained structural/text merge ([CRDTs vs. OT](../topics-concepts/crdts-vs-operational-transform.md))                     |

## Relevance to `id`, `Super`, `Fleet` & Local-First Workflows

- **Scoped Edge Sync**: Willow's 3D range model aligns cleanly with [ID Wants Protocol](../protocols-standards/id-wants-protocol.md) and [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md), letting mobile/Android or browser clients request bounded time-window + path-prefix slices without pulling full history.
- **Complementary Layering**: Store large immutable payloads via [BLAKE3 & Bao Verified Streaming](../protocols-standards/blake3-bao-verified-streaming-content-addressing.md) while using Willow-style 3D metadata entries for mutable indexes and expiration.

## Related Catalog Entries

- [BLAKE3 Merkle Tree Hashing & Bao Verified Streaming](../protocols-standards/blake3-bao-verified-streaming-content-addressing.md)
- [p2panda Local-First Crates, Group Encryption & Access Control CRDT (Starter Draft)](../protocols-standards/p2panda-bamboo-log-sync-capabilities.md)
- [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)
- [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## Sources

- [Willow Confidential Sync Specification](https://willowprotocol.org/specs/confidential-sync/index.html)
- [Willow Protocol — Observations on Storage and Range Reconciliation (Oct 2, 2026)](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)
