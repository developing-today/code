---
slug: willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026
title: "Willow Protocol & Meadowcap (Final, Nov 2025): Willow'25 Profile, 3D Range-Based Set Reconciliation, True Deletion, LCMUX, Drop Format & willow-rs"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - willow25-meadowcap-and-drop-format-for-id-offline-sync.md
---

# `Willow` Protocol & `Meadowcap` (`Final`, Nov 2025): `Willow'25` Profile, `3D` Range-Based Set Reconciliation, True Deletion, `LCMUX`, `Drop Format` & `willow-rs`

## Summary

**`Willow`** (`willowprotocol.org`) is a peer-to-peer data-store specification family designed to solve append-only P2P bloat by supporting **true deletion via prefix overwriting** across a 3-dimensional coordinate space (`SubspaceId` × `Path` × `Timestamp`). In late 2025, **`Meadowcap`** (Willow's cryptographic capability-delegation system) reached **`Final` status (Nov 21, 2025)** alongside the **`Willow'25`** canonical parameter profile, **`Drop Format`** (`Candidate` for sneakernet/offline transfer), and a refactored **Confidential Sync** protocol with streaming payload verification and an independent **`LCMUX`** multiplexer—with first-party Rust (`willow-rs`) and TypeScript (`willow-js`) implementations.

## Architecture & Evolution

- **3D Data Model & True Deletion**:
  - Every `Entry` maps `(SubspaceId, Path, Timestamp)` to a content-addressed `Payload` (up to $2^{64}-1$ bytes).
  - Store joins automatically prune any older entry `e1` whenever a newer entry `e2` exists on a parent/prefix path (`e2.path` is a prefix of `e1.path` and `e2.timestamp > e1.timestamp`)—enabling **bounded storage and true deletion** without tombstones accumulating forever!
- **`3D` Range-Based Set Reconciliation (RBSR)**:
  - Peers compare range fingerprints over 3D boxes `(SubspaceRange, PathRange, TimeRange)`: matching hashes finish immediately; mismatched ranges bisect recursively in parallel until small enough to transmit entries directly.
- **`Meadowcap` (`Final`, Nov 21, 2025)**:
  - Supports both **Owned Namespaces** (root namespace key delegates capabilities to user keys restricted to nested `Area`s) and **Communal Namespaces** (each user owns their own `SubspaceId = UserPublicKey` with zero-delegation write capabilities).
- **`Willow'25`, `Drop Format` & `LCMUX` (Oct 26, 2025)**:
  - **`Willow'25`**: Recommended concrete cryptographic/encoding parameter suite across Data Model, `Meadowcap`, Confidential Sync, and Drop Format.
  - **`Drop Format` (`Candidate`)**: Compact offline/sneakernet encoding supporting entries _with or without_ payloads.
  - **Confidential Sync (`Proposal`) & `LCMUX`**: Upgraded for MITM resistance, transport encryption, and streaming payload verification, with multiplexing split into standalone `LCMUX`.

## Design Trade-Offs & Failure Modes

- **Confidential Sync Still `Proposal`**: While `Meadowcap` is `Final` and `Drop Format` is `Candidate`, Confidential Sync was demoted to `Proposal` in Oct 2025 pending completion of the Rust implementation—so network sync wire details may still churn before freezing.
- **Timestamp & Padding Hygiene**: Prefix-overwrite deletion depends on entry timestamps (clock skew can misorder overwrites), and encrypted payloads require nonce + length padding to hide equal-plaintext and size metadata.

## Cross-Platform, Wasm & Android Implications

- Both **`willow-rs`** (Rust, `docs.rs`) and **`willow-js`** (browser/Deno TypeScript) exist natively, making Willow + `Drop Format` immediately testable across browser Wasm, Android, and desktop `id` nodes.

## Concrete Relevance to `developing-today/code`

- **`id` Capability-Scoped Sync & Sneakernet**: Prototype **[`Willow'25` + `Meadowcap` + `Drop Format` for `id` offline/sneakernet sync](willow25-meadowcap-and-drop-format-for-id-offline-sync.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Meadowcap` `Final` status (Nov 21, 2025), Owned vs. Communal namespace delegation model, Oct 26, 2025 `Willow'25` parameter profile, `Drop Format` (`Candidate`, payload-less entries), Confidential Sync (`Proposal`, MITM resistance + streaming verification + standalone `LCMUX`), `willow-rs` / `willow-js` implementations, and 3D prefix-overwrite join + RBSR rules are verified from `willowprotocol.org/specs/meadowcap/`, `willowprotocol.org/more/changes/`, and `jzhao.xyz/thoughts/Willow-Protocol`.

## Primary Citations

- [Willow Protocol — `Meadowcap` Specification (`Final` as of Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — Changelog (`Willow'25`, `LCMUX`, `Drop Format`, `willow-rs`, Oct 26, 2025)](https://willowprotocol.org/more/changes/)
- [Jacky Zhao — `Willow Protocol` Technical Breakdown (3D RBSR, Prefix Deletion & Encrypted Payloads)](https://jzhao.xyz/thoughts/Willow-Protocol)
