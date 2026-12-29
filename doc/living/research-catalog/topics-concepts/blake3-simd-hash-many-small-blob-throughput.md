# BLAKE3 Multi-Blob SIMD (`hash_many`) Optimization for Small-Blob Merkle & Content-Addressed Stores

- **Slug**: `blake3-simd-hash-many-small-blob-throughput`
- **Category**: `topics-concepts`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [`iroh-blobs` v0.90–v0.105 & 16 KiB Bao Chunk Groups](../software-tools/iroh-blobs-0105-irpc-bao-chunk-groups.md)
  - [Willow Drop Format & Sneakerweb Sync](../protocols-standards/willow-drop-format-sneakerweb-sync.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## 1. Executive Summary & Problem Statement

**BLAKE3** achieves multi-GB/s throughput on large files by hashing 4–16 independent 1,024-byte chunks simultaneously inside a single CPU's SIMD lanes (`NEON` width = 4, `AVX2` width = 8, `AVX-512` width = 16). However, when a content-addressed store, CRDT log, or patch verifier hashes **millions of independent small blobs (<=1 KiB each)** one by one using `blake3::hash()`, **BLAKE3's internal intra-file SIMD parallelism goes completely unused**—every call executes only 1 lane!

In October 2025, the Iroh engineering team published a deep dive demonstrating how to repurpose BLAKE3's internal `Platform::hash_many` SIMD primitive across _independent_ small blobs, unlocking **2.34x single-thread speedup on Apple Silicon NEON** and **~8.5x multi-core speedup with Rayon** (verified upstream benchmark).

## 2. Architecture & Low-Level Mechanics

### Repurposing `Platform::hash_many` Across Independent Blobs

To hash `MAX_SIMD_DEGREE` independent 1,024-byte blobs in parallel without altering BLAKE3's cryptographic specification:

1. **Disable Counter Increment (`IncrementCounter::No`, counter = `0`)**: Normally `hash_many` increments the chunk counter (`0, 1, 2, ...`) for sequential chunks of one file. Setting `IncrementCounter::No` with counter `0` ensures every SIMD lane computes chunk `0` of its own independent blob.
2. **Set Root & Boundary Flags**: A 1,024-byte BLAKE3 chunk is compressed in 64-byte blocks. Passing `flag_start = CHUNK_START`, `flag_end = CHUNK_END`, and adding the **`ROOT`** flag on the final block causes each lane to emit the exact cryptographic **root hash** (identical bit-for-bit to `blake3::hash()`) rather than an intermediate chaining value.
3. **Strict Alignment Constraints**: The caller must supply exactly `platform::MAX_SIMD_DEGREE` slices (e.g., 4 on NEON, 16 on AVX-512) whose lengths are multiples of the 64-byte block size; trailing/variable-length remainders fall back to scalar `blake3::hash()`.

### Verified Upstream Benchmarks (1,048,576 x 1 KiB Blobs = 1 GiB, Oct 2025)

| Configuration (Apple Silicon 10-Core NEON)             | Elapsed Time   | Throughput      | Speedup                                 |
| :----------------------------------------------------- | :------------- | :-------------- | :-------------------------------------- |
| Standard `blake3::hash()` loop (1 thread)              | **1,282.1 ms** | ~0.82 GiB/s     | 1.00x (baseline)                        |
| SIMD `hash_many` across blobs (1 thread, NEON width 4) | **547.3 ms**   | ~1.96 GiB/s     | **2.34x**                               |
| SIMD `hash_many` + Rayon (10 cores)                    | **151.5 ms**   | **~7.09 GiB/s** | **~8.46x** (vs. single-thread baseline) |

_Note_: Wider x86_64 `AVX-512` (SIMD degree 16, e.g., AMD Threadripper / Zen 4–5) yields substantially higher single-thread scaling than 4-wide NEON (inference from SIMD width; benchmark directly on target hardware).

## 3. Design Trade-offs & Failure Modes

- **Internal/Hazmat API Coupling**: The public `blake3` crate exposes `hazmat` chaining-value APIs for single-blob incremental hashing, but multi-blob `Platform::hash_many` requires careful flag management (`CHUNK_START | CHUNK_END | ROOT`). Omitting `ROOT` silently produces an intermediate chaining value instead of a valid BLAKE3 digest—always enforce a differential property test asserting `hash_many(batch)[i] == blake3::hash(batch[i])`.
- **Variable-Length Padding Penalty**: Real-world CRDT operations and small files rarely have uniform 64-byte-multiple sizes; bucketing blobs by size class (or hashing only uniform-sized 1 KiB pages/leaves in batch) is necessary to avoid SIMD lane divergence.

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`aarch64` NEON)**: Gains the same ~2.3x single-core small-blob speedup on ARM64 phones, lowering battery draw during local-first sync and archive verification.
- **Wasm (`wasm32-simd128`)**: 128-bit Wasm SIMD matches NEON's 4-wide lane width, making batched small-blob hashing viable in browser workers if compiled with `+simd128`.

## 5. Relevance to `developing-today/code` (`id`, `Fleet`, Homelab Threadripper)

- **Fast Verification of Small-Chunk Archives & CRDT Ops (`id` / `Fleet`)**: Hashing thousands of small `id` graph nodes, CRDT operations, or SQLite 4 KiB pages (e.g., LTX / WAL frame verification) can use fixed-size `hash_many` batching to saturate AVX-512 on the Threadripper cluster (~7+ GiB/s).
- **Differential PBT Guardrail**: Any custom `hash_many` wrapper in `developing-today/code` must include a `proptest` verifying bit-exact equivalence against reference `blake3::hash()`.

## 6. Primary Citations & Links

- [Iroh Blog — Hashing Multiple Blobs with BLAKE3 (Oct 15, 2025)](https://www.iroh.computer/blog/hashing-multiple-blobs-with-BLAKE3)
