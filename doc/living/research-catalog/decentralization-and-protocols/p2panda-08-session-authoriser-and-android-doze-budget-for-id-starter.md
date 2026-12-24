# `p2panda` 0.8 Session Authoriser & Android Doze Budget for `id` (Starter Draft)

- **Slug**: `p2panda-08-session-authoriser-and-android-doze-budget-for-id-starter`
- **Category**: Local-First Sync Authorization & Mobile Soak Testing
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [`p2panda` v0.8.0 (Nov–Dec 2026 Refresh)](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md)
  - [`p2panda` v0.6–v0.8 & v1-RC Modular Rust Crates](./p2panda-v06-to-v08-and-v1-rc-2025-2026-modular-rust-crates-core-net-stream-encryption-and-archiving-aquadoggo-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Wrapping `p2panda-net v0.8.0`'s **Sync session authoriser** behind an `id` facade crate provides peer-level blocklisting and capability gating on top of `iroh 1.4.1`, provided we verify topic-channel memory stability and bounded log compaction on Android before committing to production.

## Open Questions & Prototype Plan

1. Run a 4-hour Android soak test against `p2panda-net v0.8.0` (`iroh 1.4.1`) to confirm whether repeated topic subscriptions still leak broadcast channels.
2. Wire `p2panda-core`'s deterministic `Rng` into a simulation harness testing partition/rejoin with the Hackable Sync API.
3. Define a log-pruning / checkpoint compaction policy so mobile peers stay well below the ~78 MB/year unbounded-growth trajectory.
