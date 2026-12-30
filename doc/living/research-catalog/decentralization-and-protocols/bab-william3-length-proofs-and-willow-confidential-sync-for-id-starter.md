---
title: "Bab / WILLIAM3 Constant-Size Length Proofs & Willow Confidential Sync for `id`"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# Bab / WILLIAM3 Constant-Size Length Proofs & Willow Confidential Sync for `id`

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [Bab & WILLIAM3 vs. BLAKE3 / `bao-tree` Verified Streaming (2026)](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md) and [`bao-tree` 16 KiB Outboard Bitfields & Willow'25](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)).

## Executive Assessment

Adopting **Bab / `WILLIAM3`** on `id`'s Willow sync payload channel while retaining **BLAKE3 / `bao-tree`** for `iroh-blobs` and Cloudflare/Nix artifact distribution is technically viable, **provided** `id` treats `WILLIAM3` strictly as a Willow protocol-boundary digest rather than replacing its content-addressed blob store. A critical upstream specification update changes the protocol target: [Willow Confidential Sync](https://willowprotocol.org/specs/confidential-sync/index.html) (Proposal, 2025-11-21) is **currently paused** while the `worm-blossom` maintainers focus on the [Willow Transfer Protocol (WTP)](https://willowprotocol.org/specs/wtp/) (Proposal, 2026-10-16), which natively parameterizes Bab `k`-grouped light verifiable streams (`k: U8`, `left_skip`, `right_skip`, and `available` chunk prefixes).

---

## 1. Verified Primary-Source Facts

### 1.1 Bab / `WILLIAM3` Cryptographic & Structural Specification

Per Aljoscha Meyer's [Bab Specification](https://bab-hash.org/spec):

- **Fixed parameters**: `WILLIAM3` fixes `chunk_size = 1024` bytes and `width = 32` bytes (256-bit labels), using distinct initialization vectors `IV0..IV7` (`0xc88f633b`, `0x4168fbf2`, `0x6ba32583`, `0xb0ff1847`, `0xac57e47d`, `0xa8931330`, `0x796a4645`, `0x6b28a3ee`), derived as the BLAKE3 digest of the ASCII string `WILLIAM3`.
- **Mode scope**: `WILLIAM3` defines normal hashing and 256-bit keyed hashing only; it omits BLAKE3's key-derivation (KDF) mode and extendable-output (XOF) mode.
- **Chunk vs. inner node encoding**:
  - Leaf `hash_chunk` sets the counter `t = 0` (omitting chunk indices). This enables deduplicating or caching identical chunks (such as zero-filled blocks), explicitly trading away BLAKE3's chunk-index-based constant-time anti-optimization guard.
  - Inner `hash_inner` sets `t` to the unsigned 64-bit little-endian byte length of the covered substring and incorporates an `is_root` flag for subtree-freeness. The Bab specification mandates encoding covered length even when length proofs are not used to prevent invalid-tree slice attacks.
- **Constant-size length proofs (Section 3.3)**: For any input exceeding one chunk (`> 1024` bytes), a Bab length proof consists solely of the 8-byte length plus the left and right root child labels (`2 * 32` bytes) = **72 bytes total ($O(1)$)**. By contrast, a BLAKE3/Bao length proof requires `8 + 2 * h * 32 + 1024` bytes ($O(\log N)$)—for example, **1,160 bytes** for a 4,096-byte string.

### 1.2 Verified Streaming Wire Overhead Comparison

From [Bab Specification](https://bab-hash.org/spec) Sections 4.1–4.4 and [Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges):

| Streaming Mode                               | Chunk / Group Size                                  | Label Overhead (Approx.)                         | Verification Delay              | Slice / Deduplication Primitives                                    |
| -------------------------------------------- | --------------------------------------------------- | ------------------------------------------------ | ------------------------------- | ------------------------------------------------------------------- |
| Bab baseline verifiable stream               | 1 KiB (`chunk_size = 1024`)                         | ~3.1% (`32 / 1024`)                              | 1,023 B                         | Full binary tree labels                                             |
| Bab light verifiable stream                  | 1 KiB (left labels omitted except every 32nd layer) | ~1.6% (`33/64` of baseline)                      | 1,023 B (unchanged)             | Omits left labels except every $\lceil 1024/32 \rceil = 32$nd layer |
| Bab $k$-grouped light stream ($k=4$)         | 16 KiB ($2^4 \cdot 1024$ B)                         | ~0.1%                                            | 16,383 B ($2^4 \cdot 1024 - 1$) | `left_skip` / `right_skip` (`0..=64`) for non-overlapping slices    |
| `bao-tree` 16 KiB chunk group (`iroh-blobs`) | 16 KiB                                              | ~0.2% (outboard ~0.4% pre-group / ~0.2% grouped) | 16,384 B                        | Outboard bitfield + range requests over `redb` + filesystem         |

### 1.3 Willow'25, Confidential Sync Pause, and WTP

- **[Willow'25](https://willowprotocol.org/specs/willow25/)** (Proposal, 2025-05-17): Specifies Ed25519 keys verified strictly via `ed25519_dalek::VerifyingKey::verify_strict`, `WILLIAM3` as the payload digest, 4,096-byte path limits, a `Nose_XX_ED25519_ChaChaPoly_WILLIAM3` handshake (12-byte nonce `AEAD_CHACHA20_POLY1305`), and `transform_payload` defined as a Bab light verifiable stream without a leading length indicator.
- **[Willow Confidential Sync](https://willowprotocol.org/specs/confidential-sync/index.html)** (Proposal, 2025-11-21): Uses LCMUX over five logical channels (`ReconciliationChannel = 0`, `DataChannel = 1`, `OverlapChannel = 2`, `CapabilityChannel = 3`, `PayloadRequestChannel = 4`). **Specification status**: explicitly marked as **paused** while `worm-blossom` prioritizes WTP.
- **[Willow Transfer Protocol (WTP)](https://willowprotocol.org/specs/wtp/)** (Proposal, 2026-10-16): Active sync transport that natively parameterizes Bab `k`-grouping (`k: U8`), `left_skip`, `right_skip`, and `available` chunk prefixes across `RequestEntries`, `RequestPayloadSlice`, and `SendPayloadSlice`.

### 1.4 Upstream BLAKE3 1.8.x SIMD & Maintenance Status

Per [crates.io / docs.rs `blake3` 1.8.9](https://docs.rs/crate/blake3/latest) and [BLAKE3 Releases](https://github.com/BLAKE3-team/BLAKE3/releases/):

- `blake3 1.8.0` exposed `blake3::hazmat` primitives (useful for custom tree/mode experiments).
- `blake3 1.8.3` improved `wasm32_simd` throughput by ~20%.
- `blake3 1.8.9` fixed AVX2 and AVX-512 out-of-bounds overreads in assembly kernels.

---

## 2. Vendor & Upstream Claims vs. Unverified Benchmarks

- **Upstream claim (Bab spec)**: Bab's light verifiable stream cuts label count by `33/64` (~48.4% reduction vs. full verifiable stream) with zero increase in verification delay (`1,023` B), and $k$-grouping at $k=4$ halves label overhead relative to standard 16 KiB Merkle outboards (~0.1% vs. ~0.2%). _Status_: Mathematically verified from tree geometry in the spec; empirical mobile battery/CPU impact on `id` payloads has **not** yet been benchmarked locally.
- **Upstream claim (BLAKE3 1.8.3 release notes)**: `wasm32_simd` throughput improved by ~20%. _Status_: Upstream release note figure; `WILLIAM3` does not ship an audited upstream SIMD Rust crate matching `blake3 1.8.9`'s NEON/AVX2/AVX-512/Wasm SIMD assembly coverage yet.
- **Unverified / Speculative**: Whether a `WILLIAM3` implementation built on `blake3::hazmat` (or custom compression kernels) achieves parity with `blake3 1.8.9` on Android ARM64 NEON and browser `wasm32-simd128` without losing memory-safety guarantees or introducing maintenance burden.

---

## 3. Answering Open Design Questions (Concrete Calculations & Thresholds)

### 3.1 Wire Overhead on `id` Mobile Payloads (100 KB–50 MB)

Evaluating `k=4` (16 KiB groups) vs. `k=0` light streams across typical `id` mobile payloads:

| Payload Size       | Bab Light ($k=0$, ~1.6%) | Bab $k=4$ Light (~0.1%) | `bao-tree` 16 KiB (~0.2%) | Savings ($k=4$ Bab vs. `bao-tree`) |
| ------------------ | ------------------------ | ----------------------- | ------------------------- | ---------------------------------- |
| 100 KB (102,400 B) | ~1.6 KB                  | ~102 B                  | ~205 B                    | ~103 B (negligible)                |
| 1 MB (1,048,576 B) | ~16.4 KB                 | ~1.0 KB                 | ~2.0 KB                   | ~1.0 KB                            |
| 10 MB              | ~164 KB                  | ~10.2 KB                | ~20.5 KB                  | ~10.3 KB                           |
| 50 MB              | ~819 KB                  | ~51.2 KB                | ~102.4 KB                 | ~51.2 KB                           |

**Decision threshold**: On 100 KB–50 MB payloads, switching from `bao-tree` 16 KiB groups to Bab $k=4$ saves only **~0.1% of bytes (~51 KB on a 50 MB file)**. Wire overhead alone does **not** justify replacing `bao-tree`. The real structural advantage of Bab / `WILLIAM3` is (a) **72-byte $O(1)$ length proofs** when verifying untrusted Willow entry lengths without downloading trailing chunks, and (b) native **WTP slice resumption (`left_skip`, `right_skip`, `available`)** and **Willow'25 interoperability**.

### 3.2 Dual-Digest Indexing vs. Single Storage-Layer Abstraction

- **Recommendation (Speculation / Architecture)**: Keep `iroh-blobs` (`BLAKE3` + `bao-tree` 16 KiB outboards) as `id`'s primary local blob store and Nix/Cloudflare artifact addressing layer, and add a **thin dual-digest index table** (`blake3_hash <-> william3_hash`, plus `byte_len` and optional cached 72-byte root-child proof) at the Willow sync adapter boundary.
- **Why not single-digest `WILLIAM3` everywhere**: `iroh-blobs`, Nix binary caches, and Cloudflare R2 artifact verification all rely on standard BLAKE3 / SHA-256. Replacing `iroh-blobs`'s native digest breaks upstream Iroh interoperability and forfeits `blake3 1.8.9`'s audited NEON/AVX-512/Wasm SIMD kernels.

### 3.3 Android & Wasm SIMD Throughput

- Because `WILLIAM3` uses the same BLAKE3 compression function with distinct `IV0..IV7` and `t` semantics, any pure-Rust `WILLIAM3` crate will trail `blake3 1.8.9` by 3x–8x on mobile ARM64 NEON and `wasm32_simd` unless it delegates chunk compression to SIMD kernels (e.g., via `blake3::hazmat` or dedicated NEON/SIMD128 intrinsics).
- **Actionable gate**: Do not enable `WILLIAM3` on hot mobile sync paths in `id` until a benchmark harness verifies `WILLIAM3` hashing throughput exceeds 250 MB/s on Android ARM64 and 100 MB/s on `wasm32-simd128` without `unsafe` UB regressions.

---

## 4. Concrete Relevance to Platform Architecture

- **`id` (local-first identity & sync)**: Track **WTP** (`willowprotocol.org/specs/wtp/`) rather than the paused Confidential Sync draft as the target sync wire protocol if/when Willow interop is prioritized. Store `WILLIAM3` digests as secondary metadata indexed alongside `iroh-blobs` BLAKE3 hashes; leverage 72-byte length proofs to enforce per-entry quota checks before streaming large payloads.
- **Roc**: No direct language dependency, though a pure-Roc `WILLIAM3` reference verifier could be compiled as a deterministic Wasm test vector oracle.
- **Launchpad**: Continue using BLAKE3 / SHA-256 for signed release artifacts and Cloudflare Nix binary cache manifests; do not introduce `WILLIAM3` into deployment pipelines.
- **Super & Fleet**: For cross-node blob replication and edge sync across Fleet nodes, `bao-tree` 16 KiB outboards over `iroh-blobs` remain the lower-risk default; revisit WTP + Bab $k=4$ only if Willow namespace-capability federation becomes a first-class Fleet requirement.
