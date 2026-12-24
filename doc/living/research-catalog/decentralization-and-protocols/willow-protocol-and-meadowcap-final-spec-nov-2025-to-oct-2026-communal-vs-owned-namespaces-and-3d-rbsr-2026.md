---
slug: willow-protocol-and-meadowcap-final-spec-nov-2025-to-oct-2026-communal-vs-owned-namespaces-and-3d-rbsr-2026
title: "Willow Protocol & Meadowcap Final Spec (Nov 2025 – Oct 2026): Communal vs. Owned Capability Namespaces, 3D Range-Based Set Reconciliation & earthstar-project Archival"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md
  - automerge-3-and-repo-3-alpha-nov-2026-subduction-sedimentree-keyhive-beekem-and-author-masking-2026.md
---

# `Willow Protocol` & `Meadowcap` Final Spec (Nov 2025 – Oct 2026): Communal vs. Owned Capability Namespaces, `3D Range-Based Set Reconciliation` & `earthstar-project` Archival

## Summary

The **`Willow Protocol`** family reached major specification maturity with **`Meadowcap`** marked **Status: Final (as of November 21, 2025)** and its **`3D Range-Based Set Reconciliation` (`3D RBSR`)** reference paper updated in **October 2026**. `Meadowcap` unifies **Communal Namespaces** (where every `UserPublicKey` controls its own subspace without a root admin) and **Owned Namespaces** (where a root `NamespacePublicKey` delegates area-restricted read/write capability chains across `(subspace, path, timestamp)` regions). Critically for Rust adopters, however, **`earthstar-project/willow-rs` and `earthstar-project/willowprotocol.org` are now archived on GitHub**—so production integration requires auditing active successor implementations rather than depending on archived crates.

## Architecture & Evolution

- **`Meadowcap` Final Capability Model (Nov 21, 2025)**:
  - Parameterized cleanly over `namespace_signature_scheme`, `user_signature_scheme`, `is_communal(NamespacePublicKey) -> bool`, and strict path bounds (`max_component_length`, `max_component_count`, `max_path_length`) shared with Willow.
  - **Delegation Chains**: Alfie signs his capability + Betty's `UserPublicKey` restricted to a tighter 3D `Area`; Betty can further attenuate and delegate to Gemma—answering _to whom_, _read vs. write_, _which entries_, and _cryptographic validity_ purely offline with zero central auth server.
  - Plugs directly into Willow's `AuthorisationToken` and `is_authorised_write` hooks to verify every replicated entry.
- **3D Range-Based Set Reconciliation (`2026`)**:
  - Syncs arbitrary 3D slices of `(subspace, path_prefix, time_range)` using cryptographic range fingerprints, supporting **true deletion/pruning** (overwriting older timestamps or prefix-pruning without unbounded tombstones).

## Design Trade-Offs & Failure Modes

- **Capability Revocation Complexity**: Pure offline bearer-style delegation chains (`Meadowcap`, `UCAN`) cannot instantly revoke a delegated write capability without out-of-band revocation lists, short time-bounded `Area` windows, or group key rotation (`Keyhive`/`BeeKEM`).
- **Archived Reference Repos**: Because `earthstar-project/willow-rs` (Apache-2.0) and `earthstar-project/willowprotocol.org` were archived in late 2025, adopting Willow in Rust requires verifying actively maintained upstream forks (e.g., `worm-blossom` / `iroh-willow`) or implementing the finalized spec directly.

## Cross-Platform, Wasm & Android Implications

- Pure cryptographic spec (`Ed25519` + `BLAKE3` compatible) with deterministic bounded paths—ideal for `wasm32`, mobile, and offline-first peer sync once paired with an actively maintained Rust codec.

## Concrete Relevance to `developing-today/code`

- **Offline Capability AuthZ for `id`**: Compare **[`Meadowcap` (3D area capabilities) vs. `Keyhive` (`BeeKEM` CGKA) and `UCAN` for `id`](meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Meadowcap` `Status: Final (as of 21.11.2025)`, Communal vs. Owned namespace models (`is_communal`, `SubspaceId == UserPublicKey`, shared `max_component_*`/`max_path_length`, `AuthorisationToken`/`is_authorised_write`), `3D Range-Based Set Reconciliation` reference (`Oct 2, 2026`), and the **Public archive** status of `earthstar-project/willow-rs` and `earthstar-project/willowprotocol.org` on GitHub are verified directly from `willowprotocol.org` and `github.com/earthstar-project`.

## Primary Citations

- [Willow Protocol — `Meadowcap` Final Specification (Status: Final, Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — Observations on Storage and `3D Range-Based Set Reconciliation` (Oct 2, 2026 PDF)](https://willowprotocol.org/assets/references/3b2fe31f78bc558f3a9d6f6723d816d5fcf748959cb41378e8439746352d6a01.pdf)
- [GitHub — `earthstar-project` Organization (`willow-rs` & `willowprotocol.org` Archive Status)](https://github.com/earthstar-project)
