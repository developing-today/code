---
slug: automerge-35-samod-keyhive-beekem-and-subduction-hyper-2026
title: "Automerge 3.5 / Rust 0.12 (Sep 2026), Samod 0.15, Keyhive (BeeKEM) & Subduction (subduction_hyper / axum)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - subduction-hyper-axum-and-keyhive-for-id-sync-relay.md
---

# `Automerge 3.5` / Rust `0.12` (Sep 2026), `Samod 0.15`, `Keyhive` (`BeeKEM`) & `Subduction` (`subduction_hyper` / `axum`)

## Summary

By **September 2026**, Ink & Switch's **`Automerge`** ecosystem matured from a standalone CRDT into a full local-first Rust/JS stack: **`Automerge v3.5.0` JS / `v0.12.0` Rust** (first-class per-change `author` metadata for upcoming signed provenance/revocation, `get_marks` sped up from **`9.05 ms` to `1.6 us`** on 100K-char text), **`Samod v0.15.0`** (Rust repository with transport-bound authenticated peer IDs), **`Keyhive` + `BeeKEM`** (hardened group key agreement + formal written threat model), and **`Subduction v0.17` / `subduction_hyper`** (embeddable WebSocket sync relay mounting straight inside any Rust `hyper`/`axum` HTTP server).

## Architecture & Evolution

- **Core CRDT (`Automerge 3.0` -> `3.5.0` / Rust `0.12.0`, Sep 24, 2026)**:
  - Stores an optional durable `author` identifier in the first change of each actor—surviving merge/save/load as the foundation for cryptographic signatures and access revocation.
  - Indexed `get_marks` (`#1571`) cut rich-text mark lookups at the end of a 100K-character run from `9.05 ms` to `1.6 us`; Wasm bindings now chunk large list insertions to eliminate stack overflows.
- **Sync & Security Layers**:
  - **`Samod v0.15.0` & `automerge-repo v2.6.0-alpha`**: `Samod` binds transports to authenticated peer IDs; `Subduction` (`v0.17.x` / `@automerge/subduction v0.23.0`) now propagates subscriptions strictly upstream (`#298`) so hub/relay servers stop fanning out every subscription to every client, and **`subduction_hyper`** provides an `axum` extractor feature flag to mount sync inside existing Rust API servers!
  - **`Keyhive` (`BeeKEM`)**: Open-sourced local-first E2EE + access-control layer for CRDTs, hardened for concurrent group membership changes and now backed by an explicit written threat model and glossary.

## Design Trade-Offs & Failure Modes

- **Convergence != Semantic Correctness**: As Ink & Switch's own August 2026 `Livelymerge` critique notes, deterministic CRDT convergence alone does not guarantee application-level invariants without schema/validation or causal guards.
- **Pre-1.0 Auth/Sync Flux**: `Keyhive` and `Subduction` (`0.17.x`) are rapidly evolving; teams should review `Keyhive`'s written threat model for known design-vs-code gaps before relying on revocation in production.

## Cross-Platform, Wasm & Android Implications

- Pure Rust core with first-class Wasm/JS (`@automerge/automerge`), `autosurgeon v0.14.0`, and CRAN/Windows ARM64 native bindings—allowing `id` web and Rust native clients to share one document format and `axum` sync relay.

## Concrete Relevance to `developing-today/code`

- **Unified `axum` Sync Relay**: Evaluate **[`subduction_hyper` (`axum`) + `Keyhive` for `id` sync relay](subduction-hyper-axum-and-keyhive-for-id-sync-relay.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Automerge v3.5.0` JS / `v0.12.0` Rust, `autosurgeon v0.14.0`, `samod v0.15.0`, `author` field, `get_marks` `9.05 ms -> 1.6 us` (`#1571`), `Keyhive` `BeeKEM` concurrent membership hardening + written threat model, `Subduction v0.17.x` upstream-only subscriptions (`#298`), and `subduction_hyper` `axum` extractor are verified from `automerge.org/blog/2026-september/` (Sep 24, 2026) and `automerge.org/blog/2026-august/`.

## Primary Citations

- [Automerge Blog — This Month in Automerge: September '26 (`3.5.0`, `Samod 0.15`, `Keyhive`, `subduction_hyper`, Sep 24, 2026)](https://automerge.org/blog/2026-september/)
- [Automerge Blog — This Month in Automerge: August '26 (Convergence vs. Correctness)](https://automerge.org/blog/2026-august/)
- [Ink & Switch — Dispatch Archive (2025–Oct 2026)](https://www.inkandswitch.com/newsletter/)
