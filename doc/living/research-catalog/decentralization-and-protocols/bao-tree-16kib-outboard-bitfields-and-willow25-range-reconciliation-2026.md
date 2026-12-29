# bao-tree BLAKE3 Verified Streaming Storage Internals & Willow'25 / Earthstar 11 Status (2026)

- **Slug**: `bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026`
- **Category**: Content-Addressed Storage, BLAKE3 Verified Streaming & Range Reconciliation
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [bao-tree Bitfield Persistence & Willow'25 Sync Benchmark for id Starter](./bao-tree-bitfield-persistence-and-willow25-sync-benchmark-for-id-starter.md)
  - [BLAKE3 1.8.0–1.8.9 & bao-tree Hazmat/Wasm SIMD Hardening (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Negentropy 1D vs. Willow 3D RBSR Sync Starter](./negentropy-1d-vs-willow-3d-rbsr-sync-starter.md)
  - [Meadowcap Capabilities vs. Keyhive & UCAN for id](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Two complementary pillars of content-addressed P2P sync crystallized in **2026**: practical disk-layout engineering for **BLAKE3 verified streaming (`bao-tree` / `iroh-blobs`)** and formal specification work around **Willow'25** 3D range-based set reconciliation. On the storage side, `iroh-blobs` documented why storing **16 KiB chunk-group outboards** separately from raw data (`<hash>.data` + `<hash>.outboard`) and persisting a third **`<hash>.bitfield`** file is essential to avoid multi-minute startup rehashing on multi-gigabyte ML models and disk images ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)). On the protocol side, the **Willow'25** parameter specification and October 2026 _Observations on Storage and Range Reconciliation_ formalized 3D range reconciliation, while **Earthstar 11** (the Willow-based rebuild) remained in beta without out-of-the-box P2P connectivity comparable to Iroh's Rust stack ([Willow Oct 2026 Storage & Reconciliation Paper](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf), [Evolu Local-First Comparison](https://www.evolu.dev/docs/comparison), [Restoration Software ADR-1](https://restoration.software/posts/adr-1/)).

## 2. `bao-tree` / `iroh-blobs` Verified-Streaming Disk Internals

| Artifact / Mechanism              | Design Choice in `iroh-blobs`                                                                                                       | Problem Solved                                                                                              |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `<hash>.data` + `<hash>.outboard` | Separate raw payload from Merkle outboard tree                                                                                      | Raw files remain directly usable/mmap-able without stripping interleaved hashes                             |
| **16 KiB Chunk Groups**           | Store outboard nodes down to 16 KiB groups instead of 1,024-byte BLAKE3 leaf chunks                                                 | Slashes outboard disk overhead while preserving fine-grained verified range requests                        |
| **On-Disk Partial Entries**       | Partial downloads always live on disk (even below inline DB threshold); tiny blobs below 16 KiB jump directly `unknown -> complete` | Avoids slow database write amplification on incremental inline blob updates                                 |
| **`<hash>.bitfield`**             | Persisted third file tracking `valid_ranges`, updated alongside data and outboard writes                                            | Eliminates multi-minute startup scans recomputing valid ranges across multi-GB ML weights or VM disk images |

- **Why BLAKE3 Speed Alone Is Not Enough**: Even though BLAKE3 hashes at multi-GB/s with SIMD, cold-starting a node with dozens of partially downloaded multi-gigabyte blobs (ML checkpoints, container/VM images) and recomputing `valid_ranges` from disk takes minutes. Persisting `<hash>.bitfield` turns resume into an `O(1)` metadata load at the cost of keeping three files crash-consistent ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).

## 3. Willow'25 Specification & Earthstar 11 Reality Check

- **Willow'25 & 3D Range Reconciliation**: The `Willow'25` parameter profile (`willowprotocol.org/specs/willow25/`) and October 2026 _Observations on Storage and Range Reconciliation_ advance 3D range-based set reconciliation across `(subspace, path, timestamp)` coordinates with prefix deletion and fine-grained capability scoping ([Willow Oct 2026 Paper](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)).
- **Earthstar 11 Adoption Gap**: Despite Willow's strong theoretical model, practitioner evaluations note that **Earthstar 11** (the Willow-backed successor) never exited beta and historically lacked turnkey P2P NAT traversal/discovery compared to **Iroh**'s production Rust QUIC stack ([Evolu Comparison](https://www.evolu.dev/docs/comparison), [Restoration Software ADR-1](https://restoration.software/posts/adr-1/)).

## 4. Trade-Offs & Failure Modes

- **Crash Consistency Across 3 Files**: Splitting `<hash>.data`, `<hash>.outboard`, and `<hash>.bitfield` requires careful write ordering or lazy bitfield verification on unclean shutdown so a stale bitfield never marks unverified bytes as valid.
- **Spec Elegance vs. Transport Ecosystem**: Choosing Willow today requires supplying or bridging your own NAT-traversing transport (e.g., running Willow sync over Iroh QUIC streams) rather than relying on Earthstar 11 for turnkey P2P discovery.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Nix Cache)

- **Large Artifact & Nix/ML Blob Sync**: Any `id` or `fleet` blob store handling resumable multi-GB downloads (Nix NARs, VM images, ML weights) should follow `iroh-blobs`'s 16 KiB `bao-tree` chunk-group outboard + persisted `.bitfield` pattern so restarts resume instantaneously without full-file rehashing.
- **Sync Layer Selection**: Keep **Iroh** as the transport/connectivity substrate for `id` and `fleet`; evaluate Willow'25 strictly as an upper-layer 3D range-reconciliation algorithm over Iroh streams rather than adopting Earthstar 11 as a standalone stack.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `iroh-blobs` separate `<hash>.data` / `<hash>.outboard` / `<hash>.bitfield` layout, 16 KiB chunk-group outboard granularity (vs. 1,024-byte BLAKE3 chunks), on-disk partial entry rule, direct `unknown -> complete` jump for sub-chunk-group blobs, Willow'25 / Oct 2026 _Observations on Storage and Range Reconciliation_ publication, and Earthstar 11 beta / P2P discovery limitations are verified directly from `iroh.computer`, `willowprotocol.org`, `evolu.dev`, and `restoration.software`.
