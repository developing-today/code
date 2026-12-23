---
slug: willow-protocol-meadowcap-final-2025-2026
title: "Willow Protocol, Meadowcap (Final), Willow'25 Bundle, LCMUX, and Drop Format (2025–2026)"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - willow-lcmux-drop-format-sneakernet.md
  - ../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Willow Protocol, Meadowcap (Final), Willow'25 Bundle, LCMUX, and Drop Format (2025–2026)

## Summary

By late 2025–2026, the **Willow Protocol** matured from an academic local-first data-model spec into a concrete, multi-language capability-secured sync ecosystem: **Meadowcap** reached **Final** status (`2025-11-21`), the **Willow'25** recommended parameter bundle (`bab_rs` / `WILLIAM3`) standardized interoperable defaults, **Drop Format** (sneakernet/offline bundle sync) reached **Candidate**, **LCMUX** split out as an independent multiplexing specification, and byte-compatible implementations now span **Rust** (`willow-rs`), **TypeScript** (`willow-js`/`meadowcap-js`), and **pure Go** (`willow-go` for iOS XCFramework and Android AAR via `gomobile`).

## Architecture & Evolution

- **3D Willow Data Model + True Deletion**: Organizes entries by `(NamespaceId, SubspaceId, Path)` + timestamp, supporting prefix-overwrite and payload pruning so devices can reclaim storage (unlike append-only logs that grow monotonically).
- **Meadowcap Capability System (Final, Nov 21, 2025)**:
  - **Two Namespace Ownership Models**: **Owned namespaces** (all capabilities chain from a namespace secret key) and **Communal namespaces** (each `SubspaceId` equals a `UserPublicKey`, giving every author their own sovereign subspace inside a shared namespace).
  - **Delegatable Area-Scoped Capabilities**: Any capability holder can mint attenuated child capabilities for another `UserPublicKey`, restricted to a specific 3D `Area` (subspace, path prefix, time bounds), verified via `meadowcap_is_authorised_write`.
- **Willow'25 Parameter Bundle & Transport Evolution (Oct 2025)**:
  - **Willow'25**: Concrete interoperable choices for Willow Data Model, Meadowcap, Confidential Sync, and Drop Format (using `WILLIAM3` / `bab_rs` hashing).
  - **Confidential Sync (formerly WGPS)**: Overhauled for MITM resistance via Read Access/Confidentiality + Handshake & Transport Encryption + streaming payload verification (temporarily returned to Proposal status while the Rust implementation catches up).
  - **[LCMUX & Drop Format](willow-lcmux-drop-format-sneakernet.md)**: Multiplexing extracted into standalone `LCMUX`; `Drop Format` promoted to Candidate with compact encoding and payload-less entry drops for sneakernet/intermittent links.

## Design Trade-Offs & Failure Modes

- **Confidential Sync Spec Churn**: While Meadowcap is Final and Drop Format is Candidate, Confidential Sync's MITM-hardening overhaul reset it to Proposal—production network sync adopters must pin compatible `willow-rs` / `willow-js` revisions.
- **No Built-In CRDT Merge Semantics**: Willow syncs immutable/overwritable blobs by `(subspace, path, timestamp)` rather than merging concurrent rich-text edits; collaborative document apps layer CRDTs (such as [Automerge 3.0](../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md)) on top of Willow entries or choose one model per workload.
- **Capability Revocation**: Like all pure offline capability chains (UCAN/Meadowcap), revoking a delegated key before its time-bound expires requires external coordination or namespace rotation.

## Cross-Platform, Wasm & Android Implications

- **Browser/Wasm**: `willow-js` and `meadowcap-js` run natively in browsers and Deno.
- **Android & iOS**: `willow-go` (pure Go, no `cgo`, byte-compatible with `willow_rs v0.7.0`) compiles directly into Android AARs and iOS XCFrameworks via `gomobile`, while `willow-rs` compiles natively for Rust/Android NDK targets.

## Concrete Relevance to `developing-today/code`

- **Sovereign Identity & Local-First Sync (`id`, `atlas`, `launchpad`)**: Meadowcap's communal namespaces (`SubspaceId == UserPublicKey`) and delegated `Area` capabilities map cleanly to `id`'s key-centric identity and [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md) without requiring a centralized ACL database for every edge sync.
- **Offline/Sneakernet Delivery**: Willow's Drop Format offers a compact, verifiable envelope model for offline-first game cartridges, notes, or air-gapped sync bundles.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Meadowcap `Final` status (`2025-11-21`), Willow'25 bundle, Confidential Sync MITM hardening and Proposal status, LCMUX extraction, Drop Format Candidate status, `willow-rs`, `willow-js`, and `willow-go` byte-compatibility goals (`willow_rs v0.7.0`) are documented in official Willow specs/changelogs and the `Deln0r/willow-go` repository.

## Primary Citations

- [Willow Protocol — Meadowcap Specification (Final, Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — News, Improvements & Necessary Changes (Oct 26, 2025)](https://willowprotocol.org/more/changes/)
- [Deln0r/willow-go — Pure-Go Willow & Meadowcap (`willow_rs v0.7.0` compat)](https://github.com/Deln0r/willow-go)
