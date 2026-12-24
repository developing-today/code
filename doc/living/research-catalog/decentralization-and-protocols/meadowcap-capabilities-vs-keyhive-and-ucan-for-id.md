---
slug: meadowcap-capabilities-vs-keyhive-and-ucan-for-id
title: "Comparing Meadowcap (3D Area Capabilities) vs. Keyhive (BeeKEM CGKA) & UCAN for Offline AuthZ in id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - willow-protocol-and-meadowcap-final-spec-nov-2025-to-oct-2026-communal-vs-owned-namespaces-and-3d-rbsr-2026.md
---

# Comparing `Meadowcap` (3D Area Capabilities) vs. `Keyhive` (`BeeKEM` CGKA) & `UCAN` for Offline AuthZ in `id`

## Starter Summary

Contrasts [`Meadowcap` Final (Nov 2025) offline capability chains](willow-protocol-and-meadowcap-final-spec-nov-2025-to-oct-2026-communal-vs-owned-namespaces-and-3d-rbsr-2026.md) against `Keyhive` (`BeeKEM` PCS/FS key rotation) and `UCAN` for `id`'s local-first authorization layer.

## Key Questions for `r2` Promotion

1. **Active Rust Crate Audit**: Verify maintained Rust Willow/Meadowcap crates after `earthstar-project/willow-rs` archival.
2. **Revocation Semantics**: Decide whether time-bounded `Meadowcap` areas suffice or full `BeeKEM` forward secrecy is required.

## Primary Citations

- [Willow Protocol — `Meadowcap` Final Spec](https://willowprotocol.org/specs/meadowcap/)
