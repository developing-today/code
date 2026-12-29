# `bao-tree` Bitfield Persistence & Willow'25 Sync Benchmark for `id`

- **Slug**: `bao-tree-bitfield-persistence-and-willow25-sync-benchmark-for-id-starter`
- **Category**: Verified Blob Storage & Set Reconciliation
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [bao-tree BLAKE3 Verified Streaming Storage Internals & Willow'25 / Earthstar 11 Status (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
  - [BLAKE3 1.8.0–1.8.9 & bao-tree Hazmat/Wasm SIMD Hardening (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Negentropy 1D vs. Willow 3D RBSR Sync Starter](./negentropy-1d-vs-willow-3d-rbsr-sync-starter.md)
  - [Meadowcap Capabilities vs. Keyhive & UCAN for id](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Extending [bao-tree BLAKE3 Verified Streaming Storage Internals & Willow'25 / Earthstar 11 Status (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md), this deep dive specifies two concrete engineering protocols and benchmark designs for `id` and `fleet`:

1. **Crash-Safe 3-File `bao-tree` Bitfield Resumption**: Adopting `iroh-blobs`'s ordered-`fsync` protocol across `<hash>.data`, `<hash>.obao4` (16 KiB chunk-group outboard), and `<hash>.bitfield` so multi-gigabyte partial blobs resume in `O(1)` metadata load time instead of multi-minute startup rehashing ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
2. **Willow'25 Confidential Sync over Iroh QUIC Streams**: Mapping Willow'25's 5 logical channels (`ReconciliationChannel`, `DataChannel`, `OverlapChannel`, `CapabilityChannel`, `PayloadRequestChannel`) directly onto multiplexed Iroh QUIC streams under a dedicated ALPN on `iroh::Router`—gaining 3D `(subspace, path, timestamp)` range reconciliation without depending on Earthstar 11's discovery layer ([Willow Confidential Sync Spec](https://willowprotocol.org/specs/confidential-sync/index.html), [Iroh Blobs Protocol Docs](https://docs.iroh.computer/protocols/blobs)).

## 2. Crash-Safe `bao-tree` Bitfield Persistence Protocol

### 2.1 Storage Layout & 16 KiB Granularity

`iroh-blobs` separates raw blob bytes from Merkle verification metadata so files remain directly `mmap`-able and zero-copy exportable (`FsStore` + `ExportMode::TryReference`) ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges), [Iroh Blobs Docs](https://docs.iroh.computer/protocols/blobs)):

| Parameter / Artifact     | `iroh-blobs` Design                                          | Engineering Impact                                                                                                                        |
| :----------------------- | :----------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **Chunk-Group Size**     | **16 KiB** (`obao4` = $2^4 imes 1 ext{ KiB}$ BLAKE3 chunks)  | Cuts outboard size by ~16× vs. raw 1 KiB `bao` leaves while detecting corrupt data within at most 16 KiB                                  |
| **Inline Threshold**     | **16 KiB** default for inline data & inline outboard         | Blobs `<= 16 KiB` require **zero** outboard file; larger blobs store external `<BLAKE3_HEX>.obao4` files                                  |
| **Bitfield Persistence** | `<hash>.bitfield` alongside `<hash>.data` and `<hash>.obao4` | Avoids scanning every 16 KiB group via `bao_tree::valid_ranges` on node restart (which takes minutes on multi-GB ML weights or VM images) |

### 2.2 Ordered-`fsync` Crash-Consistency Algorithm

Persisting a validity bitfield introduces a dangerous invariant: a bit in `<hash>.bitfield` must **never** claim a chunk group is valid unless both the corresponding payload bytes in `<hash>.data` and Merkle nodes in `<hash>.obao4` are already durable on disk. `iroh-blobs` solves this without per-chunk `fsync` stalls ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)):

1. **Unordered Fast Writes**: As verified 16 KiB chunk groups arrive over the network, write payload bytes to `<hash>.data` and hashes to `<hash>.obao4` in any order with **no `fsync`**.
2. **In-Memory Bitfield Staging**: Record newly completed chunk-group bits strictly in an in-memory bitfield delta structure—never mutating `<hash>.bitfield` on disk yet.
3. **Periodic Barrier Commit**: At regular checkpoint intervals, issue `fsync` on `<hash>.data` and `<hash>.obao4` first; only after both return success, write the dirty bitfield ranges to `<hash>.bitfield` and `fsync` `<hash>.bitfield`.
4. **Crash Recovery**: If power fails before step 3 completes, any newly written `.data`/`.obao4` chunks are simply invisible in `.bitfield` and safely re-fetched; no corrupt or unverified byte is ever marked valid.

## 3. Willow'25 Confidential Sync over Iroh QUIC Streams

Rather than adopting Earthstar 11 as a transport stack, `id` can run **Willow'25 Confidential Sync** directly over `iroh::Endpoint` + `iroh::Router` using a dedicated ALPN (e.g., `/developing-today/id-willow25/1`), assigning each Willow logical channel to a QUIC stream ([Willow Confidential Sync Spec](https://willowprotocol.org/specs/confidential-sync/index.html), [Iroh Blobs Docs](https://docs.iroh.computer/protocols/blobs)):

| Willow Channel ID & Name        | Key Messages                                                                                                              | Role in 3D `(subspace, path, timestamp)` Sync                                                                                                                                                                              |
| :------------------------------ | :------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0 — `ReconciliationChannel`** | `ReconciliationSendFingerprint` (`RangeInfo`, `Fingerprint`)                                                              | Exchanges fingerprints of `LengthyAuthorisedEntries` across intersecting `AreasOfInterest` to bisect differing 3D ranges                                                                                                   |
| **1 — `DataChannel`**           | `ReconciliationAnnounceEntries` (`is_empty`, `want_response`, `will_sort`), `ReconciliationSendEntry` (`entry`, `offset`) | Transfers missing entries and payload chunks; setting `will_sort: true` (ascending by `subspace_id`, then lexicographic `path`) lets the receiver omit already-held entries from its reply in **constant memory (`O(1)`)** |
| **2 — `OverlapChannel`**        | Overlap handle bindings                                                                                                   | Binds intersecting `AreasOfInterest` between initiator (`Alfie`) and responder (`Betty`)                                                                                                                                   |
| **3 — `CapabilityChannel`**     | Capability handle bindings                                                                                                | Negotiates scoped read/write authorizations (e.g., Meadowcap) per namespace/area                                                                                                                                           |
| **4 — `PayloadRequestChannel`** | Payload request handle bindings                                                                                           | Requests specific payload chunks outside range reconciliation (integrating cleanly with `bao-tree` 16 KiB verified ranges)                                                                                                 |

## 4. Benchmark Plan & Trade-Offs for `id` / `fleet`

### 4.1 Proposed Benchmark Matrix

| Benchmark Suite                       | Workload                                                                                                 | Metrics to Capture                                                                                 | Decision Threshold                                                            |
| :------------------------------------ | :------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------- |
| **B1 — Cold-Start Partial Resume**    | 10 × 4 GiB partial blobs (50% complete) on NVMe + SATA SSD                                               | Cold-start time-to-first-request (`<hash>.bitfield` vs. full `bao_tree::valid_ranges` BLAKE3 scan) | Confirm `< 50 ms` bitfield load vs. multi-second/minute full scan             |
| **B2 — Checkpoint Interval Overhead** | Streaming 2 GiB blob over local QUIC with barrier `fsync` every `1 s` vs. `5 s` vs. `64 MiB`             | Throughput (MB/s), p99 write stall (ms), max re-download loss on `SIGKILL`                         | Pick default checkpoint cadence with `< 3%` throughput penalty                |
| **B3 — Willow'25 3D RBSR over Iroh**  | 10k / 100k entries across 16 subspaces with 0.1%, 1%, and 10% divergence (`will_sort: true` vs. `false`) | Round trips, bytes transferred, peak RSS, and wall time vs. flat `HashSeq` / Negentropy 1D sync    | Quantify overhead of 3D bisection when subspace/path prefix pruning is active |

### 4.2 Failure Modes & Cross-Platform / Wasm / Android Implications

- **Database Write Amplification on Inline Blobs**: Storing up to 16 KiB inline values alongside small keys in a B-tree database degrades write throughput; `iroh-blobs` explicitly flags key-value separated engines (such as `fjall`) as a future optimization ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Android & Wasm Storage Limits**: Android flash storage and browser OPFS/IndexedDB exhibit much higher `fsync` latency than desktop NVMe; longer checkpoint intervals (`5–10 s` or `16–32 MiB`) prevent UI jank on mobile while keeping worst-case crash re-download bounded.
- **Unsorted Entry Memory Spike**: In Willow Confidential Sync, if a peer sends `will_sort: false`, a memory-constrained receiver (mobile/Wasm) cannot deduplicate in constant space and must either allocate linear memory or transmit redundant entries ([Willow Confidential Sync Spec](https://willowprotocol.org/specs/confidential-sync/index.html)). `id` should mandate `will_sort: true`.

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - `iroh-blobs`'s 16 KiB chunk-group (`obao4`) granularity, 16 KiB default inline threshold, `<hash>.data` / `<hash>.outboard` / `<hash>.bitfield` 3-file design, in-memory bitfield staging + periodic ordered-`fsync` barrier protocol, and `fjall` KV-separation note are verified directly from [Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges).
  - `iroh::Router` ALPN-based routing, `BlobTicket`, `HashSeq`, `FsStore`, and `ExportMode::TryReference` are verified from [Iroh Blobs Protocol Docs](https://docs.iroh.computer/protocols/blobs).
  - Willow Confidential Sync's 5 logical channels (`0`–`4`), `Alfie`/`Betty` roles, `ReconciliationSendFingerprint`, `ReconciliationAnnounceEntries` (`will_sort` constant-space omission guarantee), and `ReconciliationSendEntry` are verified from [Willow Confidential Sync Spec](https://willowprotocol.org/specs/confidential-sync/index.html).
- **Vendor / Upstream Claims**:
  - `iroh-blobs` reports that scanning multi-GB ML models or disk images with `valid_ranges` at startup takes "many minutes" even with BLAKE3 ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Speculation / Open Benchmarks**:
  - Benchmark suites `B1`–`B3`, the `/developing-today/id-willow25/1` ALPN mapping, and the `< 3%` checkpoint overhead / `< 50 ms` cold-start targets are **proposed measurement plans** for `id` and `fleet`, not yet executed in-repo.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id` (Blob Store & Sync Engine)**: Adopts the ordered-`fsync` `.data`/`.obao4`/`.bitfield` protocol for crash-safe multi-GB blob resumption, and can prototype Willow'25 3D range reconciliation (`will_sort: true`) as an optional ALPN handler on `iroh::Router` alongside existing journal/gossip sync.
- **`Fleet` & Cloudflare Nix Binary Cache**: Large Nix NARs, container layers, and VM/ROC Arcade asset bundles benefit directly from 16 KiB `bao-tree` verified range requests and instant restart recovery across edge nodes.
- **`Launchpad`, `Super` & Roc**: `Launchpad` build caches can stream verified partial artifacts without full-file re-downloads after spot-runner preemption, while `Super` / Roc desktop & mobile clients can safely pause and resume large downloads across flaky networks with bounded RAM (`will_sort: true`).

## 7. Primary Citations & Links

- [Iroh Blog — Blob Store Design Challenges (March 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [Iroh Docs — Blobs Protocol (`iroh-blobs`, `Router`, `FsStore`)](https://docs.iroh.computer/protocols/blobs)
- [Willow Protocol — Confidential Sync Specification](https://willowprotocol.org/specs/confidential-sync/index.html)
- [Willow Protocol — Observations on Storage and Range Reconciliation (Oct 2026 PDF)](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)
