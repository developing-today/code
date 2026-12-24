---
slug: p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026
title: "p2panda Modular Rust Stack (2025–2026): Data-Type-Agnostic p2panda-net on Iroh, Convergent p2panda-auth Access-Control CRDT, p2panda-encryption (PCS/FS), p2panda-spaces & Post-Internet Broadcast Logs"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - p2panda-auth-and-encryption-vs-keyhive-for-id.md
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md
---

# `p2panda` Modular Rust Stack (2025–2026): Data-Type-Agnostic `p2panda-net` on `Iroh`, Convergent `p2panda-auth` Access-Control CRDT, `p2panda-encryption` (PCS/FS), `p2panda-spaces` & Post-Internet Broadcast Logs

## Summary

Refactored into a **data-type-agnostic, modular MIT/Apache-2.0 Rust crate suite** (`github.com/p2panda/p2panda`), **`p2panda`** decouples P2P transport, sync, group encryption, and offline-first authorization so local-first apps can mix and match individual crates alongside **`Automerge`**, **`Yjs`**, or raw byte payloads—building directly on **`Iroh`**, **`BLAKE3`**, **`Ed25519`**, **`QUIC`**, **`PlumTree`/`HyParView`**, and **`Double Ratchet`** while remaining broadcast-only and compatible with BLE, LoRa, packet radio, and USB sneakernet.

## Architecture & Evolution

- **Modular Crate Architecture (MIT / Apache-2.0)**:
  - **`p2panda-core`**: Lightweight, fork-tolerant append-only logs (replacing `Bamboo`) with `BLAKE3` integrity, `Ed25519` provenance, causal dependency extensions, automatic pruning, and single-tombstone prefix-based deletion.
  - **`p2panda-net` & `p2panda-discovery`**: Data-type-agnostic P2P networking, confidential topic/node discovery, gossip, and local-first sync over **`Iroh`**.
  - **`p2panda-auth` (Aug 2025+)**: Eventually-consistent / convergent offline-first **Access Control CRDT** for decentralized group management with per-member permissions.
  - **`p2panda-encryption` & `p2panda-spaces`**: Decentralized group data/message encryption with **post-compromise security (PCS)**, optional **forward secrecy (FS)**, and multi-device group spaces.
  - **`p2panda-blobs`, `p2panda-sync`, `p2panda-store`, `p2panda-stream`**: Large-blob transfer, pluggable sync/storage traits, and stream processing, plus experimental **`p2panda-ffi` (UniFFI: Node.js, Python, Go)** and **`p2panda-gobject`**.

## Design Trade-Offs & Failure Modes

- **Pre-`1.0` Breaking-Change Caveat**: The repository explicitly warns that core data types and APIs remain under active development and are **not yet stable for production** until `v1.0.0`.
- **Broadcast-Only Semantics**: Optimizing for disconnected/post-internet transport means all group auth and encryption state must tolerate arbitrary message reordering and long partitions (higher complexity than centralized MLS servers).

## Cross-Platform, Wasm & Android Implications

- Pure-Rust crates compile across desktop, Linux, mobile (via UniFFI), and constrained links (BLE/LoRa); verify `Iroh` relay/Wasm compatibility for browser peers.

## Concrete Relevance to `developing-today/code`

- **Offline Group AuthZ & E2EE**: Compare **[`p2panda-auth` + `p2panda-encryption` vs. `Keyhive` (`BeeKEM`) for `id`'s multi-device encrypted groups](p2panda-auth-and-encryption-vs-keyhive-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Dual MIT/Apache-2.0 license, modular crate list (`p2panda-core`, `-net`, `-discovery`, `-sync`, `-blobs`, `-store`, `-stream`, `-spaces`, `-encryption`, `-auth`, `-ffi` UniFFI, `-gobject`), removal of `Bamboo`, `Iroh`/`BLAKE3`/`Ed25519`/`QUIC`/`PlumTree`/`HyParView`/`Double Ratchet` reuse, `p2panda-auth` convergent Access Control CRDT (Aug 27, 2025), and pre-`1.0` instability notice are verified directly from `github.com/p2panda/p2panda` and `p2panda.org`.

## Primary Citations

- [GitHub — `p2panda/p2panda`: Modular Rust Crate Suite, `p2panda-auth`, `p2panda-encryption` & Pre-`1.0` Notice](https://github.com/p2panda/p2panda)
- [p2panda Blog — Notes on Building a Convergent, Offline-First Access Control CRDT (`p2panda-auth`, Aug 27, 2025)](https://p2panda.org/2025/08/27/notes-convergent-access-control-crdt.html)
- [p2panda Blog — Modular Architecture, `Bamboo` Removal, `Iroh` Reuse & Post-Internet Broadcast (Dec 6, 2024)](https://p2panda.org/2024/12/06/p2panda-release.html)
