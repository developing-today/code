---
slug: willow-protocol-meadowcap-final-confidential-sync-lcmux-and-willow25-2026
title: "Willow Protocol (Oct 2025–Oct 2026): Meadowcap Final, Confidential Sync & LCMUX, Drop Format Candidate & willow25 Storage Indexing"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - willow25-meadowcap-vs-p2panda-auth-for-id.md
  - ../crosscutting/local-first-sync-and-p2p-relays.md
---

# `Willow Protocol` (Oct 2025–Oct 2026): `Meadowcap` Final, `Confidential Sync` & `LCMUX`, `Drop Format` Candidate & `willow25` Storage Indexing

## Summary

Between October 2025 and October 2026, the **`Willow`** P2P data-synchronization family matured across three major pillars: **`Meadowcap`** (its capability authorization spec) reached **Final** status (Nov 21, 2025), **`Drop Format`** (formerly Sideloading) reached **Candidate**, **`Confidential Sync`** (formerly `W.G.P.S.`) added MitM-resistant transport/read-confidentiality and extracted its stream multiplexer into standalone **`LCMUX`**, and an October 2026 storage paper formalized why naive 3D lexicographic indexes (`TripleStore`) cannot make every Willow `Area` contiguous.

## Architecture & Evolution

- **3D Data Model & Range Reconciliation**:
  - Entries are indexed by `(subspace, path, timestamp)` with unsigned 64-bit timestamps and half-open ranges.
  - **`Willow'25`** (`willow25` crate `v0.7.9`, Aug 27, 2026) packages recommended concrete parameters across the Data Model, Meadowcap, Confidential Sync, and Drop Format.
- **`Meadowcap` (`Final`, Nov 21, 2025)**:
  - Supports both **communal namespaces** (`SubspaceId == UserPublicKey`, zero central root key) and **owned namespaces** (root namespace key delegates authority down to narrowed 3D `Area`s via chained signatures).
  - Conforming Rust implementation ships in `willow-rs`.
- **`Confidential Sync`, `LCMUX` & `Drop Format` (Oct 26, 2025)**:
  - `Confidential Sync` added MitM resistance (Read Access & Confidentiality, Handshake & Transport Encryption), generalized `PreFingerprint -> Fingerprint` hashing, and streaming verification of partial payloads (demoted temporarily to `Proposal` while the Rust implementation catches up).
  - Multiplexing was promoted to an independent spec (**`LCMUX`**).
  - **`Drop Format`** (`Candidate`) now supports payload-less entries and tighter binary encoding for offline/sneakernet drops.

## Design Trade-Offs & Failure Modes

- **3D Storage Index Contiguity (`Oct 2, 2026` Paper)**: Proves `Areas ⊊ 3dRanges` and demonstrates that `TripleStore`-style lexicographic indexes keeping one representative per coordinate order (`@earthstar/willow 0.6.1`) cannot keep every Willow `Area` contiguous—requiring specialized multi-dimensional indexing for fast range-based set reconciliation.
- **Spec-to-Implementation Lag**: Because `Confidential Sync` underwent breaking MitM-hardening changes in Oct 2025, production adopters must track `willow-rs` / `willow25` crate alignment carefully.

## Cross-Platform, Wasm & Android Implications

- Both Rust (`willow-rs` / `willow25`) and JS (`@earthstar/willow`) implementations exist, enabling native/Android/Wasm interop and offline `Drop Format` bundles.

## Concrete Relevance to `developing-today/code`

- **`id` Capability & Partial Sync**: Compare **[`Willow'25` (`Meadowcap` + `LCMUX`) vs. `p2panda-auth` for `id`](willow25-meadowcap-vs-p2panda-auth-for-id.md)** for fine-grained namespace/path delegation and partial-range sync.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Meadowcap` `Final` (Nov 21, 2025), Oct 26, 2025 changes (`Confidential Sync` MitM hardening + streaming verification + `Proposal` status, `LCMUX` extraction, `Drop Format` `Candidate` with payload-less entries, `Willow'25` parameter set), `willow25 v0.7.9` (Aug 27, 2026), `@earthstar/willow 0.6.1`, and the Oct 2, 2026 `Areas ⊊ 3dRanges` / `TripleStore` contiguity paper are verified from `willowprotocol.org`.

## Primary Citations

- [Willow Protocol — `Meadowcap` Specification (`Final`, Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — News, Improvements & Necessary Changes (`LCMUX`, `Confidential Sync`, `Drop Format`, Oct 26, 2025)](https://willowprotocol.org/more/changes/)
- [Willow Protocol — Observations on Storage and Range Reconciliation (`Areas ⊊ 3dRanges`, Oct 2, 2026 PDF)](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)
- [Willow Protocol — `Willow'25` Recommended Parameter Set](https://willowprotocol.org/specs/willow25/)
