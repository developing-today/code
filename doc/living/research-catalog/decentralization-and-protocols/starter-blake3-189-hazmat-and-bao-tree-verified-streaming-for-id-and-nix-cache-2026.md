# Starter Draft: BLAKE3 `1.8.9` `hazmat` & `bao-tree` Verified Streaming for `id` and Cloudflare/Nix Cache

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [BLAKE3 `1.8.0`–`1.8.9` & `bao-tree` Deep Dive](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)

## Goal

Standardize on `blake3 >= 1.8.9` across Rust workspaces and evaluate `bao-tree` chunk-group outboards for incremental verified downloads in `id`, `fleet`, and the Cloudflare Nix binary cache.

## Concrete Integration Checklist

1. **Workspace Pinning**: Bump all Cargo lockfiles to `blake3 >= 1.8.9` to pull in the AVX2/AVX-512 out-of-bounds overread fix (`1.8.9`), remove the compromised `arrayref` dependency (`1.8.7`), and guarantee zero symbol collisions with [`iroh-blobs`](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md) via `blake3::hazmat`.
2. **Wasm & Worker Verification**: Enable `wasm32_simd` on Cloudflare Workers / browser verification targets (`1.8.4+` ~20% speedup).
3. **Outboard Streaming for Large Artifacts**: Store 16 KiB chunk-group `bao-tree` outboards alongside large Nix NARs or `launchpad` bundles in R2 so clients verify range-fetched chunks on the fly and retry only corrupted ranges rather than restarting multi-GB transfers.
