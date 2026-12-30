# Sedimentree & Subduction — Stratified Content-Addressed Sync for Encrypted CRDTs

- **Slug**: `sedimentree-content-addressed-crdt-sync`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Automerge 3.5, Hexane, Samod & Sedimentree](../software-tools/automerge3-hexane-samod-sedimentree.md)
  - [Samod Sans-IO Rust Sync Runtime](../software-tools/samod-rust-automerge-sync-runtime.md)
  - [Signed Validators & Offline Audit](../topics-concepts/signed-validators-offline-audit.md)

## Overview

**Sedimentree** (`sedimentree_core`) is a stratified, content-addressed data structure developed within Ink & Switch's **Subduction** workspace (`github.com/inkandswitch/subduction`) to synchronize encrypted CRDT histories across untrusted relays and peer-to-peer networks without exposing document plaintext. In November 2026, **`automerge-repo` 3.0-alpha.1** adopted Sedimentree/Subduction as its pluggable sync/storage backend.

## Initial Verified Findings (Late 2026)

- **Leading-Zero Hash Stratification**: Sedimentree organizes encrypted change fragments into hierarchical layers ("strata") determined by the count of leading zero bytes in each fragment's cryptographic hash. Comparing strata metadata enables logarithmic/incremental diffing over opaque ciphertexts.
- **Workspace Crates & Wasm**: Includes `sedimentree_core`, `sedimentree_fs_storage`, `sedimentree_wasm`, `subduction_crypto` (signed payloads & verification witnesses), `subduction_core`, `subduction_hyper` (with `axum` extractor), `subduction_wasm`, `automerge_subduction_wasm`, and `subduction_cli` (requires Rust 1.91+; ships Nix flake with NixOS & Home Manager modules).
- **Upstream-Only Subscription Routing**: Subduction v0.17.x / `@automerge/subduction` v0.23.0 (`#298`) propagates subscriptions only upstream (toward connection acceptors), eliminating relay fan-out amplification.
- **Directory Sync Ecosystem**: Tools like `darn_core` and `pushwork@3.0.0-sk.0` build Git-like conflict-free directory sync on Automerge + Subduction + Keyhive.

## Open Questions for Deep Research (`r2`)

1. Compare Sedimentree strata reconciliation round-trips and bandwidth overhead against Willow 3D RBSR and Negentropy.
2. Analyze storage compaction / garbage collection (`subduction_cli` purge semantics) when encrypted strata accumulate over years.
3. Evaluate `subduction_hyper` + `axum` inside `Fleet` / `Super` Rust services and NixOS modules.

## Primary Links

- [inkandswitch/subduction GitHub Repository](https://github.com/inkandswitch/subduction)
- [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [darn_core on docs.rs](https://docs.rs/darn_core)
