---
slug: p2panda-modular-stack-auth-crdt-and-group-encryption-2026
title: "p2panda Modular Local-First Stack (2025–2026): p2panda-auth Access-Control CRDT, Group Encryption & LoRa/BLE-Ready Core"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - p2panda-auth-pull-vs-read-separation-for-id.md
  - automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md
---

# `p2panda` Modular Local-First Stack (2025–2026): `p2panda-auth` Access-Control CRDT, Group Encryption & LoRa/BLE-Ready Core

## Summary

**`p2panda`** (`Apache-2.0`/`MIT`, EU NGI-funded) has evolved into a clean, modular Rust toolkit for local-first and offline-first P2P apps—standing out for **`p2panda-auth`** (a convergent, offline-first **Access Control CRDT** with an informal correctness argument by Dr. Erick Lavoie), **`p2panda-encryption`/`p2panda-spaces`** (decentralized group encryption with post-compromise security and optional forward secrecy), and a transport-agnostic **`p2panda-core`** engineered to run over the internet down to **packet radio, LoRa, and BLE**.

## Architecture & Evolution

- **Modular Crate Architecture (`github.com/p2panda/p2panda`)**:
  - `p2panda-core`: Extensible append-only log & protocol data types (internet, packet radio, LoRa, BLE).
  - `p2panda-net` & `p2panda-discovery`: Data-type-agnostic P2P networking, gossip, local-first sync, and confidential topic/node discovery.
  - `p2panda-sync`, `p2panda-blobs`, `p2panda-store`, `p2panda-stream`: Log sync traits, large-file transfer, pluggable storage, and stream processing.
  - **`p2panda-auth`** (released Jul–Aug 2025): Convergent, offline-first Access Control CRDT supporting nested groups (an actor can be a group) and custom access conditions.
  - **`p2panda-encryption` & `p2panda-spaces`**: Multi-device group encryption providing post-compromise security (PCS) and optional forward secrecy.
- **Three-Way Permission Separation (Jul 28, 2025)**:
  - Separates **write** (authoring valid ops), **read** (possessing decryption keys), and **pull-only replication** (allowing untrusted relay/helper peers—like a homelab node or friend's device—to store and forward encrypted logs without ever being able to decrypt them).

## Design Trade-Offs & Failure Modes

- **Pre-`1.0` API Churn**: The repository explicitly warns that core data types and user-facing APIs are **not yet stable for production** and may break before `v1.0.0`.
- **Concurrent Revocation Semantics**: Offline-first access-control CRDTs must carefully resolve concurrent admin/remove conflicts without diverging—making formal/informal convergence proofs essential.

## Cross-Platform, Wasm & Android Implications

- Experimental **`p2panda-ffi`** (Node.js, Python, Go via **UniFFI**) and **`p2panda-gobject`** (GLib/GObject) expose the high-level Rust API across mobile and desktop ecosystems.

## Concrete Relevance to `developing-today/code`

- **`id` & Homelab Relays**: Evaluate **[`p2panda-auth`'s pull-only replication vs. decrypt-read separation](p2panda-auth-pull-vs-read-separation-for-id.md)** alongside Automerge `Keyhive` for untrusted `Fleet`/Cloudflare sync mirrors.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Crate taxonomy (`p2panda-core` through `p2panda-spaces`, `p2panda-gobject`, `p2panda-ffi` via UniFFI), `Apache-2.0`/`MIT` dual license, pre-`1.0` instability warning, `p2panda-auth` convergent offline-first CRDT (Jul–Sep 2025, Dr. Erick Lavoie informal correctness argument), and pull-access vs. decrypt-read separation are verified from `p2panda.org` and `github.com/p2panda/p2panda`.

## Primary Citations

- [GitHub — `p2panda/p2panda` Modular Crate Suite & FFI Overview](https://github.com/p2panda/p2panda)
- [p2panda Blog — Access Control in Decentralised Systems (`pull` vs. `read` vs. `write`, Jul 28, 2025 / edited Sep 2, 2025)](https://p2panda.org/2025/07/28/access-control.html)
- [p2panda Blog — Notes on Building a Convergent, Offline-First Access Control CRDT (Aug 27, 2025)](https://p2panda.org/2025/08/27/notes-convergent-access-control-crdt.html)
