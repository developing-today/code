---
slug: p2panda-walkaway-stack-willow-meadowcap-group-encryption-2026
title: "p2panda 'Walkaway Stack' & Willow Meadowcap (2025–2026): Prunable Append-Only Operations, Continuous Group Encryption & Capabilities"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - p2panda-spaces-vs-keyhive-meadowcap-local-first-groups.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `p2panda` "Walkaway Stack" & `Willow` `Meadowcap` (2025–2026): Prunable Append-Only Operations, Continuous Group Encryption & Capabilities

## Summary

Across 2025–2026, **`p2panda`** matured into a modular Rust "Walkaway Stack" marching toward `v1.0.0`, combining a simple high-level Node API (`p2panda::spawn()`, `node.stream(topic)`) with prunable single-writer `Operation` logs, **`p2panda-encryption`** (offline-first continuous group encryption with post-compromise security), and active integration exploration with **Willow's `Meadowcap`** capability certificates.

## Architecture & Evolution

- **Modular Rust Stack (`github.com/p2panda/p2panda`, 2026)**:
  - High-level `p2panda` crate orchestrates `p2panda-net` (data-type-agnostic P2P gossip/sync), `p2panda-discovery` (confidential topic/node discovery), `p2panda-sync`, `p2panda-blobs`, `p2panda-encryption`, `p2panda-auth` (being renamed `p2panda-groups`), and `p2panda-spaces` (multi-device encrypted groups).
  - Cleanly separates **event delivery** (discovery, sync, acked streams surviving mobile/app crashes) from **event processing**, with experimental `p2panda-ffi` (`UniFFI` for Node.js, Python, Go) and `p2panda-gobject` (GNOME/GTK apps like Era calendar).
- **Group Ownership & `Willow` / `Meadowcap` Synergy**:
  - In the Decentralized Identity Foundation's **2026 Confidential Storage prior-art audit**, `p2panda` and **`Keyhive`** (`automerge-repo`) were the only two systems meeting every requirement for **group-owned** decentralized access control without a central sequencer (using strong concurrent removal in `p2panda` vs. Matrix's server-visible membership).
  - Both `p2panda` (`docs.rs` Nov 2026, DWeb Camp Jul 2026, FOSDEM Feb 2026) and Willow explore pairing **`Meadowcap`** (or `UCAN`) capability certificates for delegated, fine-grained permission checks alongside `p2panda-auth`/`p2panda-groups`.

## Design Trade-Offs & Failure Modes

- **Pre-`1.0` API Stability**: `p2panda`'s README explicitly warns APIs are still pre-`1.0` and subject to breaking changes until `v1.0.0` stabilizes data formats, sync semantics, and stream error handling.
- **Willow Implementation Maturity vs. Spec Elegance**: Independent evaluations (`restoration.software` ADR-1) note that while Willow's specification supports selective sync, true deletion, and capability access control (`Meadowcap`), earlier Earthstar implementations lacked turnkey P2P discovery/connectivity—making `p2panda` + `Meadowcap` an attractive bridge.

## Cross-Platform, Wasm & Android Implications

- `p2panda-ffi` (`UniFFI`) and `p2panda-gobject` target desktop, mobile (Android/GTK), and backend services; automatic stream acknowledgments specifically address mobile OS background-kill resilience.

## Concrete Relevance to `developing-today/code`

- **Local-First Group Collaboration (`id`, `super`)**: Evaluate **[`p2panda-spaces` vs. `Keyhive` vs. Willow `Meadowcap`](p2panda-spaces-vs-keyhive-meadowcap-local-first-groups.md)** for offline-first encrypted group rooms with post-compromise security and prunable logs.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `p2panda` crate lineup (`p2panda-net`/`discovery`/`sync`/`blobs`/`encryption`/`auth`/`spaces`, `p2panda-ffi` UniFFI, `p2panda-gobject`), pre-`1.0` status, high-level `p2panda::spawn()`/`node.stream(topic)` API (Mar 26, 2026), prunable fork-resilient `Operation` logs, DIF 2026 confidential-storage comparison (placing `p2panda` and `Keyhive` in the group-owned camp with strong removal), and `Meadowcap`/UCAN capability integration discussions (Jul 2025 – Nov 2026) are verified from `github.com/p2panda/p2panda`, `autonomous.zone/@p2panda`, `docs.rs`, and `github.com/decentralized-identity/confidential-storage`.

## Primary Citations

- [GitHub — `p2panda/p2panda`: Modular P2P Rust Crates & `UniFFI` Bindings](https://github.com/p2panda/p2panda)
- [p2panda — High-Level Node API, Prunable Operations & `v1.0.0` Roadmap (Mar 26, 2026)](https://autonomous.zone/@p2panda/116296878828115857)
- [DIF `confidential-storage` — 2026 Prior-Art Comparison (`p2panda`, `Keyhive`, Matrix, DWN)](https://github.com/decentralized-identity/confidential-storage/blob/master/use-cases/prior-art-comparison-2026.md?ref=blog.identity.foundation)
- [p2panda Blog — Access Control in Decentralised Systems & Willow `Meadowcap` (Jul 28, 2025)](https://p2panda.org/2025/07/28/access-control.html)
