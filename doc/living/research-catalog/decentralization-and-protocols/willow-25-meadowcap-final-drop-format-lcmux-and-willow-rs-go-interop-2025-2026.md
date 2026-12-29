---
slug: willow-25-meadowcap-final-drop-format-lcmux-and-willow-rs-go-interop-2025-2026
title: "Willow Protocol & Willow'25 Bundle (Oct–Nov 2025 – 2026): Finalized Meadowcap Capabilities, Drop Format Candidate, LCMUX Multiplexing, Streaming Payload Verification & willow-rs/willow-go Interop"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - willow25-meadowcap-and-drop-format-eval-for-id-offline-sync.md
  - p2panda-2026-modular-rust-local-first-stack-over-iroh-actor-supervision-confidential-discovery-group-encryption-and-auth-2026.md
---

# `Willow` Protocol & `Willow'25` Bundle (Oct–Nov 2025 – 2026): Finalized `Meadowcap` Capabilities, `Drop Format` Candidate, `LCMUX` Multiplexing, Streaming Payload Verification & `willow-rs`/`willow-go` Interop

## Summary

The **`Willow`** protocol family reached major specification milestones in late 2025–2026: **`Meadowcap`** (Willow's delegated capability AuthZ system supporting both communal and owned namespaces) reached **`Final` status on November 21, 2025**; **`Drop Format`** (sneakernet / offline sideloading, now supporting payload-less entries and tighter encoding) advanced to **`Candidate`**; the **`Willow'25`** canonical parameter bundle (`4096/4096/4096` path limits, `32`-byte IDs, `WILLIAM3` hash) standardized cross-implementation interop; multiplexing spun out as standalone **`LCMUX`**; and **Confidential Sync** (formerly WGPS) was hardened against MitM attacks with streaming payload verification (temporarily returned to **`Proposal`** pending the Rust reference implementation).

## Architecture & Key Capabilities

- **`Meadowcap` (`Final`, Nov 21, 2025)**:
  - **Communal Namespaces**: Each subspace is owned by its author's `UserPublicKey` (`is_communal == true`).
  - **Owned Namespaces**: Root authority stems from `NamespacePublicKey`, minting chained `OwnedCapability` delegations that monotonically restrict access to narrower `(subspace, path, time)` `Area`s.
  - **Write Verification**: Entries carry a `MeadowcapAuthorisationToken` validated locally by `meadowcap_is_authorised_write` without any central AuthZ server.
- **`Willow'25`, `Drop Format` & Cross-Language Interop**:
  - `Drop Format` packages verifiable Willow entries (even without payloads) for USB/air-gapped/sneakernet delivery.
  - **`willow-rs`** (`earthstar-project/willow-rs`, with `SimpleStoreSled`) and pure-Go **`willow-go`** (`Deln0r/willow-go`, no-cgo mobile XCFrameworks/AARs) now verify byte-for-byte encoder compatibility against `willow_rs v0.7.0` and Ed25519 delegation chains.

## Design Trade-Offs & Failure Modes

- **Confidential Sync Still `Proposal`**: While the Data Model, `Meadowcap` (`Final`), and `Drop Format` (`Candidate`) are solid, network-level **Confidential Sync** was intentionally demoted to `Proposal` after its Oct 2025 MitM/streaming overhaul until `willow-rs` implements it—meaning live network sync wire formats may still shift.

## Concrete Relevance to `developing-today/code`

- **`id` Air-Gapped / Sneakernet Sync**: Evaluate **[`Willow'25` `Meadowcap` capabilities & `Drop Format` offline bundles for `id` destructive-edit & sneakernet sync](willow25-meadowcap-and-drop-format-eval-for-id-offline-sync.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Meadowcap` `Final` status (Nov 21, 2025), Oct 26, 2025 overhaul (`Willow'25`, `Drop Format` `Candidate` with payload-less entries, `LCMUX`, Confidential Sync MitM hardening + streaming verification + demotion to `Proposal`), `willow-rs` (`SimpleStoreSled`), and `willow-go` byte-compat with `willow_rs v0.7.0` (`4096/4096/4096` limits, `WILLIAM3`) are verified directly from `willowprotocol.org`, `earthstar-project/willow-rs`, and `Deln0r/willow-go`.

## Primary Citations

- [Willow Protocol — `Meadowcap` Specification (`Final` as of Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — News & Spec Status Changes (`Willow'25`, `LCMUX`, `Drop Format`, Oct 26, 2025)](https://willowprotocol.org/more/changes/)
- [GitHub — `earthstar-project/willow-rs` (Rust Reference Implementation)](https://github.com/earthstar-project/willow-rs)
- [GitHub — `Deln0r/willow-go` (Pure-Go `Willow'25` + `Meadowcap`, Byte-Compat with `willow_rs v0.7.0`)](https://github.com/Deln0r/willow-go)
