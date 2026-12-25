---
slug: p2panda-modular-p2p-auth-encryption-2025-2026
title: "p2panda (p2panda-rs, 2025–2026): Modular Rust P2P Stack, Convergent Access-Control CRDT & Group Encryption"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - p2panda-discovery-confidential-topic-sync.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `p2panda` (`p2panda-rs`, 2025–2026): Modular Rust P2P Stack, Convergent Access-Control CRDT & Group Encryption

## Summary

Unlike monolithic P2P frameworks, **`p2panda`** decomposes local-first networking into composable, data-type-agnostic Rust crates (`p2panda-core`, `p2panda-net`, [`p2panda-discovery`](p2panda-discovery-confidential-topic-sync.md), `p2panda-sync`, `p2panda-blobs`, `p2panda-auth`, `p2panda-encryption`, `p2panda-spaces`). Across 2025–2026, it introduced a **convergent, offline-first authorization CRDT (`p2panda-auth`)** with an informal correctness argument and **decentralized group/message encryption (`p2panda-encryption`)** targeting post-compromise security and optional forward secrecy under out-of-order delivery and forked group states.

## Architecture & Evolution

- **Composable Crate Stack**:
  - `p2panda-core`: Signed, content-hashed append-only per-author DAG operations (integrity, provenance, dependency ordering, and fork detection for optional BFT).
  - `p2panda-net` & `p2panda-sync` & `p2panda-blobs`: Data-type-agnostic gossip, peer discovery, append-only log sync (plus traits for custom sync protocols), and large-file blob transfer.
- **Convergent Offline-First AuthZ (`p2panda-auth`, Jul–Sep 2025)**:
  - Supports nested groups (actors can themselves be groups) and custom access conditions, resolving concurrent offline permission edits without a central authority.
  - **Three-Way Privilege Split**: Cleanly separates **Pull/Replication** (allowing untrusted intermediate relay peers to store and forward ciphertext), **Read** (cryptographic decryption), and **Write** (authorized operation authorship).
- **Decentralized Group Encryption (`p2panda-encryption` / `p2panda-spaces`)**:
  - Designed to stay independent of any single transport, encoding, or CRDT, explicitly tolerating **out-of-order/delayed messages** ("pending" states) and **temporarily forked group memberships** when offline peers concurrently add or remove members.

## Design Trade-Offs & Failure Modes

- **Pre-1.0 API Churn**: The repository explicitly marks APIs unstable prior to `v1.0.0`, so adopters should wrap `p2panda` crates behind internal traits rather than exposing them directly in public APIs.
- **Forked-Group Ambiguity Window**: Until partitioned peers reconnect and converge, two concurrent membership views can coexist locally—applications must surface or reconcile pending states cleanly rather than assuming strict linearizability.

## Cross-Platform, Wasm & Android Implications

- Pure-Rust crate workspace with experimental **`p2panda-ffi`** (UniFFI bindings for Node.js, Python, Go—and extensible to Kotlin/Android) and **`p2panda-gobject`** (GLib/GObject introspection).

## Concrete Relevance to `developing-today/code`

- **Untrusted Relay Topology for `id` & `fleet`**: `p2panda-auth`'s separation of **pull-only replication** from **read decryption** maps directly to running untrusted homelab/Cloudflare relay nodes that keep offline devices synchronized without ever seeing plaintext user data.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Crate decomposition, experimental `p2panda-ffi`/`p2panda-gobject` bindings, pre-`v1.0.0` stability status, `p2panda-auth` convergent CRDT and pull/read/write split (Jul–Sep 2025, informal correctness argument by Dr. Erick Lavoie), and `p2panda-encryption` design goals (NLnet-funded, Radically Open Security audit plan) are documented on `github.com/p2panda/p2panda` and `p2panda.org`.

## Primary Citations

- [GitHub — p2panda/p2panda Modular Rust Stack](https://github.com/p2panda/p2panda)
- [p2panda — Notes on Building a Convergent, Offline-First Access Control CRDT (Aug 27, 2025)](https://p2panda.org/2025/08/27/notes-convergent-access-control-crdt.html)
- [p2panda — Access Control in Decentralised Systems (Jul 28, 2025; rev. Sep 2, 2025)](https://p2panda.org/2025/07/28/access-control.html)
- [p2panda — Local-First Group & Message Encryption (Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)
