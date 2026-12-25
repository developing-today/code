# Samod (`samod` & `samod-core`) — Sans-IO Rust Sync Runtime for `automerge-repo`

- **Slug**: `samod-rust-automerge-sync-runtime`
- **Category**: `software-tools`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Automerge 3.5, Hexane, Samod & Sedimentree](./automerge3-hexane-samod-sedimentree.md)
  - [Sedimentree & Subduction Stratified Sync](../protocols-standards/sedimentree-content-addressed-crdt-sync.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## Overview

**Samod** (`github.com/alexjg/samod`, Old English for _"simultaneously, together"_) is Alex Good's MIT-licensed Rust implementation of the `automerge-repo` document management, storage, and sync protocol, designed to replace the legacy `automerge-repo-rs` crate (which was wire- and disk-incompatible with JavaScript `@automerge/automerge-repo`).

## Initial Verified Findings (Late 2026)

- **Two-Crate Sans-IO Architecture**:
  - `samod-core` (v0.16.0 on crates.io, Oct 2026; ~6.9K SLoC): Pure sans-IO protocol state machine intended for deterministic testing, custom async runtimes, and FFI wrapping in non-Rust languages.
  - `samod` (v0.15.0+): High-level `async`/`await` Rust API pluggable into any runtime implementing `RuntimeHandle` (e.g., Tokio).
- **Authenticated Peer Binding**: `samod` v0.15.0 (Sep 2026) added support for binding a network transport directly to an authenticated peer ID alongside `automerge` v0.12.0.
- **Production Proof Point**: Topos Institute migrated **CatColab v0.5** (March 2026) off the Node.js `automerge-repo` sync server onto `samod`, achieving a 100% Rust backend.

## Open Questions for Deep Research (`r2`)

1. Benchmark `samod` memory and throughput under 1,000+ concurrent WebSocket peers vs. Node.js `@automerge/automerge-repo`.
2. Evaluate `samod-core` sans-IO deterministic simulation harness for property-based and model-based testing in `developing-today/code`.
3. Clarify migration path between `samod` (v2 `automerge-repo` protocol) and `subduction` (`automerge-repo` 3.0 Sedimentree backend).

## Primary Links

- [alexjg/samod GitHub Repository](https://github.com/alexjg/samod)
- [samod-core v0.16.0 on crates.io](https://crates.io/crates/samod-core)
- [automerge/automerge-repo-rs Compatibility Notice](https://github.com/automerge/automerge-repo-rs)
- [CatColab v0.5 Rust Backend Migration](https://topos.institute/blog/2026-03-23-catcolab-0-5-sandpiper/)
