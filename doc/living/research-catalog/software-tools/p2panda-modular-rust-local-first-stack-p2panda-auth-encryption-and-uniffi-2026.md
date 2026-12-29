---
slug: p2panda-modular-rust-local-first-stack-p2panda-auth-encryption-and-uniffi-2026
title: "p2panda (2025–2026): Modular Rust Local-First Stack (p2panda-core, p2panda-net, p2panda-auth Convergent Access Control CRDT & p2panda-encryption)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - p2panda-auth-pull-vs-read-separation-for-id-relay-nodes.md
---

# `p2panda` (2025–2026): Modular Rust Local-First Stack (`p2panda-core`, `p2panda-net`, `p2panda-auth` Convergent Access Control CRDT & `p2panda-encryption`)

## Summary

**`p2panda`** (`github.com/p2panda/p2panda`, dual-licensed Apache-2.0 / MIT, NLnet/EU Horizon funded) has evolved into a cleanly decomposed **11-crate Rust local-first P2P toolkit** spanning transport-agnostic signed append-only logs (`p2panda-core`, supporting Internet, packet radio, LoRa, and BLE), gossip/sync (`p2panda-net`, `p2panda-sync`, `p2panda-blobs`), a **convergent offline-first Access Control CRDT (`p2panda-auth`)**, and **decentralized group encryption (`p2panda-encryption` / `p2panda-spaces`)** with post-compromise security and optional forward secrecy.

## Architecture & Evolution

- **Modular Crate Decomposition**:
  - `p2panda-core`: Signed, hash-addressed `Operation` DAGs with per-author append-only logs (enabling fork detection / optional BFT) and explicit dependency extensions.
  - `p2panda-net` & `p2panda-discovery`: Data-type-agnostic P2P networking, confidential topic/node discovery, gossip, and local-first sync; `p2panda-blobs` handles large files.
  - **`p2panda-auth` (Jul–Sep 2025)**: Eventually-consistent/convergent authorization CRDT supporting nested groups and crucially separating **`pull` (replicate)** access from **`read` (decrypt)** access—allowing untrusted helper nodes ("Beetle") to store and relay encrypted data without ever reading it!
  - **`p2panda-encryption` & `p2panda-spaces`**: Decentralized group/message encryption tolerating out-of-order delivery, long offline partitions, and temporary group forks, with post-compromise security (PCS) and optional forward secrecy.
- **Language Bindings**: Experimental `p2panda-ffi` (Node.js, Python, Go via **UniFFI**) and `p2panda-gobject` (GLib/GObject).

## Design Trade-Offs & Failure Modes

- **Pre-`v1.0.0` Instability**: The upstream README explicitly warns that core data types and user-facing APIs are still under active development and subject to breaking changes until `v1.0.0`.
- **Pending/Forked Group States**: Without central consensus, offline concurrent group edits create valid temporary forks that applications must tolerate until causal merge.

## Cross-Platform, Wasm & Android Implications

- Pure Rust core + `UniFFI` (`p2panda-ffi`) makes Android (Kotlin) and iOS (Swift) bindings straightforward, while `p2panda-core`'s tiny transport-agnostic operations fit BLE/LoRa/offline-first mobile sync.

## Concrete Relevance to `developing-today/code`

- **`id` Untrusted Helper Relays**: Evaluate **[`p2panda-auth`'s pull-vs-read separation for `id` relay nodes](p2panda-auth-pull-vs-read-separation-for-id-relay-nodes.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: 11-crate architecture, Apache-2.0/MIT licensing, pre-`v1.0.0` instability notice, `p2panda-ffi` (UniFFI) & `p2panda-gobject`, `p2panda-auth` convergent Access Control CRDT (pull vs. read separation, edited Sep 2, 2025 with Dr. Erick Lavoie's informal correctness argument), and `p2panda-encryption` (PCS, optional forward secrecy, pending Radically Open Security audit) are verified from `github.com/p2panda/p2panda` and `p2panda.org` (2025).

## Primary Citations

- [GitHub — `p2panda/p2panda` (11-Crate Workspace, UniFFI & Pre-`v1.0.0` Notice)](https://github.com/p2panda/p2panda)
- [`p2panda` Blog — Notes on Building a Convergent, Offline-First Access Control CRDT (Aug 27, 2025)](https://p2panda.org/2025/08/27/notes-convergent-access-control-crdt.html)
- [`p2panda` Blog — Access Control in Decentralised Systems (`pull` vs. `read`, Jul 28 / Sep 2, 2025)](https://p2panda.org/2025/07/28/access-control.html)
- [`p2panda` Blog — Local-First Group & Message Encryption in `p2panda` (Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)
