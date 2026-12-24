---
created: 2026-12-23
last-modified: 2026-12-23
revision: 1
---

# Content-Addressed Bao & Merkle Verified Streaming

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#29321, #28659, #28444, #27667`
- **Related Entries:** [`iroh.md`](../software-tools/iroh.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md), [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Bao (built on BLAKE3's binary Merkle tree) enables verified streaming and random-access range proofs over content-addressed blobs: a receiver holding only a 32-byte root hash can verify every 1 KiB chunk (or chunk-group) immediately as it arrives over the network or via HTTP `Range` requests, without buffering the full object first.

## 2. Architecture / Mechanics / Specification

- **Binary Tree Over 1 KiB Leaves:** BLAKE3 computes a balanced left-leaning binary Merkle tree; Bao encodes the internal chaining values in either **combined** (interleaved with data) or **outboard** (separate `.bao` sidecar) format.
- **Byte-Range Slices:** A slice proof delivers only the sibling hashes along the root-to-leaf path for a requested byte range `[offset, offset+len)`, allowing partial verified fetches (`O(log N)` overhead) and fail-closed corruption detection before handing bytes to consumers.
- **Chunk-Group Granularity:** Grouping `2^k` leaves (e.g., 16 KiB–64 KiB, as in `iroh-blobs`) amortizes tree metadata size for multi-gigabyte archives while still supporting fast seek/range verification.

## 3. State of the Art & Prior Art

- **Ecosystem:** `iroh-blobs` uses BLAKE3 + Bao outboard collections for P2P verified streaming; BitTorrent v2 uses SHA-256 per-file Merkle trees; Nix/NAR uses flat SHA-256 hashes (requiring full download before verification).
- **Trade-offs:** BLAKE3 achieves multi-GB/s throughput via SIMD and tree parallelism, outperforming SHA-256 on CPUs without SHA extensions; outboard files add small sidecar storage (~0.1–6% depending on chunk-group size) and must stay synchronized with blob lifecycles.
- **Limitations:** Content addressing guarantees integrity, not confidentiality or freshness—mutable heads still require signed manifests/leases (`id-graph-v1`).

## 4. Related Entities for Recursive Discovery

- `iroh-blobs-chunk-groups` — tuning leaf-group sizes against R2 `Range` request latency and sidecar overhead.
- `verkle-and-range-proof-indexes` — authenticated range queries over graph triple indexes.

## Supplemental: Relevance to `developing-today/code`

Connects to sub-chunk SHA-256 leaf verification on R2 range reads in `pkgs/id-explorer/test/graph-scale-miniflare.test.mjs` (`#27756`), `iroh-blobs` integration (`#28444`), and the 40-byte graph range latency target (`#27692`). Comparing SHA-256 leaf lists vs BLAKE3/Bao outboard sidecars helps minimize read amplification on large graph packs.

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
