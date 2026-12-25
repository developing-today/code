---
slug: blake3-hazmat-api-bao-verified-streaming-2025-2026
title: "BLAKE3, the Official hazmat API & Bao Verified Streaming: Merkle Parallelism and Upstream iroh-blobs Consolidation"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../crosscutting/latency-ladder.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# BLAKE3, the Official `hazmat` API & Bao Verified Streaming: Merkle Parallelism and Upstream `iroh-blobs` Consolidation

## Summary

**BLAKE3** (specified in the BLAKE3 paper and C2SP) combines an optimized BLAKE2 compression function with a binary **Merkle tree** interior, delivering a single algorithm (hash, keyed MAC, KDF, XOF) that parallelizes across **SSE2/SSE4.1/AVX2/AVX-512/NEON/Wasm SIMD** and `rayon` threads while supporting **Bao verified streaming**. In April 2025, the upstream `blake3` crate shipped its official **`hazmat` API**, enabling `iroh-blobs` to retire its custom BLAKE3 fork and build deterministic verified streaming directly on upstream `blake3`.

## Architecture & Evolution

- **Single-Algorithm Merkle Design**:
  - Default 256-bit output with `hash`, `keyed_hash` (256-bit MAC), `derive_key` (context-separated KDF), and arbitrary-length XOF modes—immune to SHA-2 length-extension attacks.
  - Because inputs are chunked into a binary Merkle tree whose final compression sets a domain-separating `is_root` flag, hashes can be computed in parallel across SIMD lanes and CPU cores (`b3sum` routinely runs an order of magnitude faster than `sha256sum` on multi-core desktops).
- **The `hazmat` API & Bao Verified Streaming (Apr 2025)**:
  - Previously, verified-streaming protocols (`bao`, `iroh-blobs`) had to fork `blake3` or rely on private `guts` internals to compute and combine intermediate chunk/subtree chaining values before applying the final `is_root` flag.
  - Upstream `blake3`'s **`hazmat` API** officially exposes those intermediate tree-combining primitives, letting `iroh-blobs` retire its fork while guaranteeing byte-for-byte deterministic Bao verified streaming across peers.

## Design Trade-Offs & Failure Modes

- **NOT a Password Hash**: BLAKE3 is engineered to be maximally fast; using it for password storage or password-based key derivation is a critical security bug—always use **Argon2** for passwords.
- **`hazmat` Misuse Risk**: Missetting `is_root` or chunk counter indices in custom `hazmat` tree walkers breaks domain separation and produces non-standard hashes incompatible with `b3sum` and Bao—only use `hazmat` behind audited streaming crates (`bao-tree`, `iroh-blobs`).

## Cross-Platform, Wasm & Android Implications

- The official Rust `blake3` crate includes runtime x86 CPU feature detection (SSE2/SSE4.1/AVX2/AVX-512), ARM **NEON** (Android/Apple Silicon), **Wasm** optimizations, and optional `rayon` multithreading, plus C/Go/Java/Python/Wasm bindings.

## Concrete Relevance to `developing-today/code`

- **Content-Addressed Assets & Patch/Cache Verification (`id`, `launchpad`, Cloudflare Nix cache, ROC Arcade)**: BLAKE3 + Bao verified streaming lets clients verify streamed chunks of large Nix closures, game cartridges, or media blobs _before_ downloading the whole file, rejecting corrupted/malicious peers on the first bad chunk.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: BLAKE3 modes (`hash`/`keyed_hash`/`derive_key`/XOF), C2SP specification, SIMD targets (SSE2/SSE4.1/AVX2/AVX-512/NEON/Wasm), Argon2 password warning, and the April 2025 `hazmat` API allowing `iroh-blobs` to retire its BLAKE3 fork are documented in `BLAKE3-team/BLAKE3` and `iroh.computer`.

## Primary Citations

- [GitHub — BLAKE3-team/BLAKE3 Official Rust & C Implementations](https://github.com/BLAKE3-team/BLAKE3)
- [Iroh — The New BLAKE3 hazmat API (Apr 8, 2025)](https://www.iroh.computer/blog/blake3-hazmat-api)
- [Iroh — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
